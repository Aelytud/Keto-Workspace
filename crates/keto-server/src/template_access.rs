use std::collections::BTreeSet;

use async_trait::async_trait;
use k8s_openapi::api::core::v1::ConfigMap;
use k8s_openapi::apimachinery::pkg::apis::meta::v1::ObjectMeta;
use kronos_auth::Principal;
use kube::Client;
use kube::api::{Api, Patch, PatchParams};
use serde::{Deserialize, Serialize};
use tokio::sync::RwLock;

use crate::StoreError;

const CONFIGMAP_NAME: &str = "keto-template-access";
const POLICY_KEY: &str = "policy.json";

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TemplateAccessGroup {
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub members: Vec<String>,
    #[serde(default)]
    pub templates: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct UserTemplateAccess {
    pub username: String,
    #[serde(default)]
    pub templates: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TemplateAccessPolicy {
    #[serde(default)]
    pub groups: Vec<TemplateAccessGroup>,
    #[serde(default)]
    pub users: Vec<UserTemplateAccess>,
}

impl TemplateAccessPolicy {
    /// Strict default-deny check: returns `true` only if `principal` has an explicit user
    /// or group grant matching `template_name` (or `"*"`).
    #[must_use]
    pub fn allows_template(&self, principal: &Principal, template_name: &str) -> bool {
        let user_match = |u: &str| {
            u.eq_ignore_ascii_case(&principal.username)
                || u.eq_ignore_ascii_case(&principal.subject)
        };
        let tpl_match = |items: &[String]| {
            items
                .iter()
                .any(|t| t == "*" || t.eq_ignore_ascii_case(template_name))
        };

        if self
            .users
            .iter()
            .any(|u| user_match(u.username.trim()) && tpl_match(&u.templates))
        {
            return true;
        }

        self.groups.iter().any(|g| {
            let matches_group = principal
                .groups
                .iter()
                .any(|pg| pg.eq_ignore_ascii_case(g.name.trim()))
                || g.members.iter().any(|m| user_match(m.trim()));
            matches_group && tpl_match(&g.templates)
        })
    }

    /// Returns `true` when `principal` has at least one template assignment via user or group grants.
    #[must_use]
    pub fn has_any_grant(&self, principal: &Principal) -> bool {
        let user_match = |u: &str| {
            u.eq_ignore_ascii_case(&principal.username)
                || u.eq_ignore_ascii_case(&principal.subject)
        };
        if self
            .users
            .iter()
            .any(|u| user_match(u.username.trim()) && !u.templates.is_empty())
        {
            return true;
        }
        self.groups.iter().any(|g| {
            let matches_group = principal
                .groups
                .iter()
                .any(|pg| pg.eq_ignore_ascii_case(g.name.trim()))
                || g.members.iter().any(|m| user_match(m.trim()));
            matches_group && !g.templates.is_empty()
        })
    }

    pub fn normalize(&mut self) {
        self.groups.retain(|g| !g.name.trim().is_empty());
        for g in &mut self.groups {
            g.name = g.name.trim().to_string();
            g.description = g
                .description
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToString::to_string);
            g.members = dedup_clean(&g.members);
            g.templates = dedup_clean(&g.templates);
        }
        self.groups.sort_by(|a, b| a.name.cmp(&b.name));

        self.users.retain(|u| !u.username.trim().is_empty());
        for u in &mut self.users {
            u.username = u.username.trim().to_string();
            u.templates = dedup_clean(&u.templates);
        }
        self.users.sort_by(|a, b| a.username.cmp(&b.username));
    }
}

fn dedup_clean(items: &[String]) -> Vec<String> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for raw in items {
        let s = raw.trim();
        if !s.is_empty() && seen.insert(s.to_ascii_lowercase()) {
            out.push(s.to_string());
        }
    }
    out
}

#[async_trait]
pub trait TemplateAccessStore: Send + Sync {
    async fn get(&self) -> Result<TemplateAccessPolicy, StoreError>;
    async fn save(&self, policy: TemplateAccessPolicy) -> Result<TemplateAccessPolicy, StoreError>;
}

#[derive(Default)]
pub struct InMemoryTemplateAccessStore {
    inner: RwLock<TemplateAccessPolicy>,
}

impl InMemoryTemplateAccessStore {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }
}

#[async_trait]
impl TemplateAccessStore for InMemoryTemplateAccessStore {
    async fn get(&self) -> Result<TemplateAccessPolicy, StoreError> {
        Ok(self.inner.read().await.clone())
    }

    async fn save(
        &self,
        mut policy: TemplateAccessPolicy,
    ) -> Result<TemplateAccessPolicy, StoreError> {
        policy.normalize();
        *self.inner.write().await = policy.clone();
        Ok(policy)
    }
}

pub struct KubeTemplateAccessStore {
    api: Api<ConfigMap>,
    namespace: String,
    cache: RwLock<Option<TemplateAccessPolicy>>,
}

impl KubeTemplateAccessStore {
    #[must_use]
    pub fn new(client: Client, system_namespace: impl Into<String>) -> Self {
        let namespace = system_namespace.into();
        let api: Api<ConfigMap> = Api::namespaced(client, &namespace);
        Self {
            api,
            namespace,
            cache: RwLock::new(None),
        }
    }
}

#[async_trait]
impl TemplateAccessStore for KubeTemplateAccessStore {
    async fn get(&self) -> Result<TemplateAccessPolicy, StoreError> {
        if let Some(cached) = self.cache.read().await.clone() {
            return Ok(cached);
        }
        let policy = match self.api.get_opt(CONFIGMAP_NAME).await? {
            Some(cm) => cm
                .data
                .as_ref()
                .and_then(|d| d.get(POLICY_KEY))
                .and_then(|raw| serde_json::from_str::<TemplateAccessPolicy>(raw).ok())
                .unwrap_or_default(),
            None => TemplateAccessPolicy::default(),
        };
        *self.cache.write().await = Some(policy.clone());
        Ok(policy)
    }

    async fn save(
        &self,
        mut policy: TemplateAccessPolicy,
    ) -> Result<TemplateAccessPolicy, StoreError> {
        policy.normalize();
        let raw = serde_json::to_string_pretty(&policy)
            .map_err(|e| StoreError::Internal(format!("failed to encode policy: {e}")))?;
        let cm = ConfigMap {
            metadata: ObjectMeta {
                name: Some(CONFIGMAP_NAME.to_string()),
                namespace: Some(self.namespace.clone()),
                ..Default::default()
            },
            data: Some(std::collections::BTreeMap::from([(
                POLICY_KEY.to_string(),
                raw,
            )])),
            ..Default::default()
        };
        self.api
            .patch(
                CONFIGMAP_NAME,
                &PatchParams::apply("keto-server").force(),
                &Patch::Apply(&cm),
            )
            .await?;
        *self.cache.write().await = Some(policy.clone());
        Ok(policy)
    }
}
