//! Invitation links for guests without an account, and what a guest may do.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use async_trait::async_trait;
use chrono::Utc;
use k8s_openapi::apimachinery::pkg::apis::meta::v1::ObjectMeta;
use keto_core::rbac::{PERM_WORKSPACES_LAUNCH, PERM_WORKSPACES_READ};
use keto_core::{GuestInvite, GuestInviteSpec, invite_of};
use kronos_auth::{PermissionResolver, Principal, Standing};
use kronos_rbac::RbacService;
use kube::Client;
use kube::api::{Api, DeleteParams, ListParams, PostParams};
use tokio::sync::RwLock;

use crate::StoreError;

#[async_trait]
pub trait InviteStore: Send + Sync {
    async fn list(&self) -> Result<Vec<GuestInvite>, StoreError>;
    async fn get(&self, id: &str) -> Result<Option<GuestInvite>, StoreError>;
    async fn create(&self, id: &str, spec: GuestInviteSpec) -> Result<GuestInvite, StoreError>;
    /// Fine when it is gone already.
    async fn delete(&self, id: &str) -> Result<(), StoreError>;
}

fn named(id: &str, spec: GuestInviteSpec) -> GuestInvite {
    GuestInvite {
        metadata: ObjectMeta {
            name: Some(id.to_string()),
            ..Default::default()
        },
        spec,
    }
}

pub struct KubeInviteStore {
    api: Api<GuestInvite>,
}

impl KubeInviteStore {
    #[must_use]
    pub fn new(client: Client, system_namespace: &str) -> Self {
        Self {
            api: Api::namespaced(client, system_namespace),
        }
    }
}

#[async_trait]
impl InviteStore for KubeInviteStore {
    async fn list(&self) -> Result<Vec<GuestInvite>, StoreError> {
        Ok(self.api.list(&ListParams::default()).await?.items)
    }

    async fn get(&self, id: &str) -> Result<Option<GuestInvite>, StoreError> {
        Ok(self.api.get_opt(id).await?)
    }

    async fn create(&self, id: &str, spec: GuestInviteSpec) -> Result<GuestInvite, StoreError> {
        Ok(self
            .api
            .create(&PostParams::default(), &named(id, spec))
            .await?)
    }

    async fn delete(&self, id: &str) -> Result<(), StoreError> {
        match self.api.delete(id, &DeleteParams::default()).await {
            Ok(_) => Ok(()),
            Err(kube::Error::Api(e)) if e.code == 404 => Ok(()),
            Err(e) => Err(e.into()),
        }
    }
}

#[derive(Clone, Default)]
pub struct InMemoryInviteStore {
    inner: Arc<RwLock<BTreeMap<String, GuestInvite>>>,
}

#[async_trait]
impl InviteStore for InMemoryInviteStore {
    async fn list(&self) -> Result<Vec<GuestInvite>, StoreError> {
        Ok(self.inner.read().await.values().cloned().collect())
    }

    async fn get(&self, id: &str) -> Result<Option<GuestInvite>, StoreError> {
        Ok(self.inner.read().await.get(id).cloned())
    }

    async fn create(&self, id: &str, spec: GuestInviteSpec) -> Result<GuestInvite, StoreError> {
        let invite = named(id, spec);
        let mut all = self.inner.write().await;
        all.insert(id.to_string(), invite.clone());
        Ok(invite)
    }

    async fn delete(&self, id: &str) -> Result<(), StoreError> {
        self.inner.write().await.remove(id);
        Ok(())
    }
}

/// Permissions of everyone with an account from the access groups; a guest may run the one app of a
/// living invitation and nothing else.
pub struct GuestAwareResolver {
    rbac: RbacService,
    invites: Arc<dyn InviteStore>,
}

impl GuestAwareResolver {
    #[must_use]
    pub fn new(rbac: RbacService, invites: Arc<dyn InviteStore>) -> Self {
        Self { rbac, invites }
    }
}

#[async_trait]
impl PermissionResolver for GuestAwareResolver {
    async fn standing(&self, principal: &Principal, signed_in_at: Option<i64>) -> Standing {
        self.rbac.standing(principal, signed_in_at).await
    }

    async fn resolve_permissions(&self, principal: &Principal) -> anyhow::Result<BTreeSet<String>> {
        let Some(id) = invite_of(&principal.subject) else {
            return self.rbac.resolve_permissions(principal).await;
        };
        let lives = self
            .invites
            .get(id)
            .await?
            .is_some_and(|i| i.spec.expires_at > Utc::now());
        Ok(if lives {
            [PERM_WORKSPACES_READ, PERM_WORKSPACES_LAUNCH]
                .map(ToString::to_string)
                .into()
        } else {
            BTreeSet::new()
        })
    }
}
