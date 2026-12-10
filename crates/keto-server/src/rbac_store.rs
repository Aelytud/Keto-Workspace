use std::collections::BTreeSet;

use anyhow::Result;
use async_trait::async_trait;
use chrono::{DateTime, Utc};
use k8s_openapi::apimachinery::pkg::apis::meta::v1::ObjectMeta;
use keto_core::{AccessGroup, AccessGroupSpec, sanitize_k8s_name};
use kronos_rbac::{PermissionGroup, RbacStore};
use kube::Client;
use kube::api::{Api, DeleteParams, ListParams, PostParams};

const UPDATED_AT_ANNOTATION: &str = "kronos.aelytud.dev/updated-at";

/// Kubernetes CRD-backed [`RbacStore`] storing [`AccessGroup`] objects in `system_namespace`.
pub struct KubeRbacStore {
    api: Api<AccessGroup>,
    namespace: String,
}

impl KubeRbacStore {
    pub fn new(client: Client, system_namespace: impl Into<String>) -> Self {
        let namespace = system_namespace.into();
        let api: Api<AccessGroup> = Api::namespaced(client, &namespace);
        Self { api, namespace }
    }

    fn doc_name(group_name: &str) -> String {
        sanitize_k8s_name(group_name)
    }

    fn from_cr(cr: AccessGroup) -> PermissionGroup {
        let meta_name = cr.metadata.name.unwrap_or_default();
        let name = cr.spec.group_name.unwrap_or(meta_name);
        let updated_at = cr
            .metadata
            .annotations
            .as_ref()
            .and_then(|a| a.get(UPDATED_AT_ANNOTATION))
            .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
            .map_or_else(Utc::now, |dt| dt.with_timezone(&Utc));

        PermissionGroup {
            name,
            description: cr.spec.description.filter(|d| !d.trim().is_empty()),
            permissions: cr.spec.permissions.into_iter().collect::<BTreeSet<_>>(),
            builtin: cr.spec.builtin,
            auto_discovered: cr.spec.auto_discovered,
            updated_at,
        }
    }
}

#[async_trait]
impl RbacStore for KubeRbacStore {
    async fn list_groups(&self) -> Result<Vec<PermissionGroup>> {
        let list = self.api.list(&ListParams::default()).await?;
        Ok(list.items.into_iter().map(Self::from_cr).collect())
    }

    async fn get_group(&self, name: &str) -> Result<Option<PermissionGroup>> {
        let key = Self::doc_name(name);
        if let Some(cr) = self.api.get_opt(&key).await? {
            return Ok(Some(Self::from_cr(cr)));
        }
        // Fallback: search by spec.group_name if metadata name differs.
        let list = self.api.list(&ListParams::default()).await?;
        Ok(list
            .items
            .into_iter()
            .map(Self::from_cr)
            .find(|g| g.name == name))
    }

    async fn upsert_group(&self, group: &PermissionGroup) -> Result<PermissionGroup> {
        let key = Self::doc_name(&group.name);
        let annotations = std::collections::BTreeMap::from([(
            UPDATED_AT_ANNOTATION.to_string(),
            group.updated_at.to_rfc3339(),
        )]);
        let spec = AccessGroupSpec {
            group_name: Some(group.name.clone()),
            description: group.description.clone(),
            permissions: group.permissions.iter().cloned().collect(),
            builtin: group.builtin,
            auto_discovered: group.auto_discovered,
        };

        let saved = if let Some(mut existing) = self.api.get_opt(&key).await? {
            existing
                .metadata
                .annotations
                .get_or_insert_with(Default::default)
                .extend(annotations);
            existing.spec = spec;
            self.api
                .replace(&key, &PostParams::default(), &existing)
                .await?
        } else {
            let doc = AccessGroup {
                metadata: ObjectMeta {
                    name: Some(key),
                    namespace: Some(self.namespace.clone()),
                    annotations: Some(annotations),
                    ..Default::default()
                },
                spec,
            };
            self.api.create(&PostParams::default(), &doc).await?
        };
        Ok(Self::from_cr(saved))
    }

    async fn delete_group(&self, name: &str) -> Result<bool> {
        let key = Self::doc_name(name);
        match self.api.delete(&key, &DeleteParams::default()).await {
            Ok(_) => Ok(true),
            Err(kube::Error::Api(ae)) if ae.code == 404 => Ok(false),
            Err(e) => Err(e.into()),
        }
    }
}
