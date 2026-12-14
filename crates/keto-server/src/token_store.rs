use std::collections::BTreeMap;
use std::sync::{Arc, RwLock};
use std::time::{Duration as StdDuration, Instant};

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use dashmap::DashMap;
use k8s_openapi::apimachinery::pkg::apis::meta::v1::ObjectMeta;
use keto_core::{ApiToken, ApiTokenSpec, is_valid_dns_label};
use kronos_auth::{ApiTokenIdentity, ApiTokenVerifier, hash_api_token};
use kube::Client;
use kube::api::{Api, DeleteParams, ListParams, Patch, PatchParams, PostParams};
use serde::Serialize;
use serde_json::json;
use tracing::debug;

use crate::store::StoreError;

const LABEL_OWNER_HASH: &str = "keto.io/owner-hash";
const LABEL_TOKEN_HASH_PREFIX: &str = "keto.io/token-hash-prefix";
const LAST_USED_THROTTLE: StdDuration = StdDuration::from_secs(300);

/// Public API representation of a stored personal API token (secret hash never exposed).
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ApiTokenRecord {
    pub id: String,
    pub subject: String,
    pub username: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,
    pub groups: Vec<String>,
    pub name: String,
    pub token_prefix: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scopes: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expires_at: Option<DateTime<Utc>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_used_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
}

/// Parameters required to persist a newly minted API token.
#[derive(Debug, Clone)]
pub struct NewApiToken {
    pub id: String,
    pub subject: String,
    pub username: String,
    pub display_name: Option<String>,
    pub groups: Vec<String>,
    pub name: String,
    pub token_prefix: String,
    pub token_hash: String,
    pub scopes: Option<Vec<String>>,
    pub expires_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
}

impl From<&ApiTokenSpec> for ApiTokenRecord {
    fn from(spec: &ApiTokenSpec) -> Self {
        Self {
            id: spec.id.clone(),
            subject: spec.subject.clone(),
            username: spec.username.clone(),
            display_name: spec.display_name.clone(),
            groups: spec.groups.clone(),
            name: spec.name.clone(),
            token_prefix: spec.token_prefix.clone(),
            scopes: spec.scopes.clone(),
            expires_at: spec.expires_at,
            last_used_at: spec.last_used_at,
            created_at: spec.created_at,
        }
    }
}

/// Persistence abstraction for Keto personal API tokens (`ApiToken` CRDs in Kubernetes).
#[async_trait]
pub trait ApiTokenStore: Send + Sync {
    async fn list_for_subject(&self, subject: &str) -> Result<Vec<ApiTokenRecord>, StoreError>;
    async fn create(&self, input: NewApiToken) -> Result<ApiTokenRecord, StoreError>;
    async fn revoke(&self, subject: &str, id: &str) -> Result<bool, StoreError>;
    async fn verify_hash(&self, token_hash: &str) -> Result<Option<ApiTokenIdentity>, StoreError>;
}

fn hash_prefix_16(raw_or_hex: &str, already_hashed: bool) -> String {
    if already_hashed {
        raw_or_hex.chars().take(16).collect()
    } else {
        hash_api_token(raw_or_hex).chars().take(16).collect()
    }
}

fn cr_name_for_id(id: &str) -> Option<String> {
    let trimmed = id.trim().to_ascii_lowercase();
    let candidate = format!("tok-{trimmed}");
    if is_valid_dns_label(&candidate) {
        Some(candidate)
    } else {
        None
    }
}

/// Kubernetes CRD-backed [`ApiTokenStore`] persisting `ApiToken` resources in `system_namespace`.
#[derive(Clone)]
pub struct KubeApiTokenStore {
    api: Api<ApiToken>,
    namespace: String,
    update_last_used: bool,
    last_used_writes: Arc<DashMap<String, Instant>>,
}

impl KubeApiTokenStore {
    #[must_use]
    pub fn new(
        client: Client,
        system_namespace: impl Into<String>,
        update_last_used: bool,
    ) -> Self {
        let namespace = system_namespace.into();
        let api: Api<ApiToken> = Api::namespaced(client, &namespace);
        Self {
            api,
            namespace,
            update_last_used,
            last_used_writes: Arc::new(DashMap::new()),
        }
    }

    fn should_touch_last_used(&self, token_id: &str) -> bool {
        if !self.update_last_used {
            return false;
        }
        let now = Instant::now();
        if self.last_used_writes.len() > 2048 {
            self.last_used_writes
                .retain(|_, ts| now.duration_since(*ts) < LAST_USED_THROTTLE);
        }
        match self.last_used_writes.get(token_id) {
            Some(prev) if now.duration_since(*prev) < LAST_USED_THROTTLE => false,
            _ => {
                self.last_used_writes.insert(token_id.to_string(), now);
                true
            }
        }
    }
}

#[async_trait]
impl ApiTokenStore for KubeApiTokenStore {
    async fn list_for_subject(&self, subject: &str) -> Result<Vec<ApiTokenRecord>, StoreError> {
        let owner_hash = hash_prefix_16(subject, false);
        let lp = ListParams::default().labels(&format!("{LABEL_OWNER_HASH}={owner_hash}"));
        let list = self.api.list(&lp).await?;
        let mut records: Vec<ApiTokenRecord> = list
            .items
            .into_iter()
            .filter(|cr| cr.spec.subject == subject)
            .map(|cr| ApiTokenRecord::from(&cr.spec))
            .collect();
        records.sort_by_key(|r| std::cmp::Reverse(r.created_at));
        Ok(records)
    }

    async fn create(&self, input: NewApiToken) -> Result<ApiTokenRecord, StoreError> {
        let cr_name = cr_name_for_id(&input.id)
            .ok_or_else(|| StoreError::Internal(format!("invalid token id '{}'", input.id)))?;
        let labels = BTreeMap::from([
            (
                LABEL_OWNER_HASH.to_string(),
                hash_prefix_16(&input.subject, false),
            ),
            (
                LABEL_TOKEN_HASH_PREFIX.to_string(),
                hash_prefix_16(&input.token_hash, true),
            ),
        ]);
        let spec = ApiTokenSpec {
            id: input.id,
            subject: input.subject,
            username: input.username,
            display_name: input.display_name,
            groups: input.groups,
            name: input.name,
            token_prefix: input.token_prefix,
            token_hash: input.token_hash,
            scopes: input.scopes,
            expires_at: input.expires_at,
            created_at: input.created_at,
            last_used_at: None,
        };
        let doc = ApiToken {
            metadata: ObjectMeta {
                name: Some(cr_name),
                namespace: Some(self.namespace.clone()),
                labels: Some(labels),
                ..Default::default()
            },
            spec,
        };
        let created = self.api.create(&PostParams::default(), &doc).await?;
        Ok(ApiTokenRecord::from(&created.spec))
    }

    async fn revoke(&self, subject: &str, id: &str) -> Result<bool, StoreError> {
        let Some(cr_name) = cr_name_for_id(id) else {
            return Ok(false);
        };
        let Some(existing) = self.api.get_opt(&cr_name).await? else {
            return Ok(false);
        };
        if existing.spec.subject != subject {
            return Ok(false);
        }
        match self.api.delete(&cr_name, &DeleteParams::default()).await {
            Ok(_) => Ok(true),
            Err(kube::Error::Api(ae)) if ae.code == 404 => Ok(false),
            Err(err) => Err(err.into()),
        }
    }

    async fn verify_hash(&self, token_hash: &str) -> Result<Option<ApiTokenIdentity>, StoreError> {
        let prefix = hash_prefix_16(token_hash, true);
        let lp = ListParams::default().labels(&format!("{LABEL_TOKEN_HASH_PREFIX}={prefix}"));
        let list = self.api.list(&lp).await?;
        let now = Utc::now();
        let Some(matched) = list
            .items
            .into_iter()
            .find(|cr| cr.spec.token_hash == token_hash)
        else {
            return Ok(None);
        };

        if matched.spec.expires_at.is_some_and(|exp| exp <= now) {
            return Ok(None);
        }

        if let Some(cr_name) = matched.metadata.name.as_deref()
            && self.should_touch_last_used(&matched.spec.id)
        {
            let patch = json!({ "spec": { "lastUsedAt": now } });
            if let Err(err) = self
                .api
                .patch(cr_name, &PatchParams::default(), &Patch::Merge(&patch))
                .await
            {
                debug!(token_id = %matched.spec.id, error = %err, "best-effort lastUsedAt patch failed");
            }
        }

        Ok(Some(ApiTokenIdentity {
            subject: matched.spec.subject,
            username: matched.spec.username,
            display_name: matched.spec.display_name,
            groups: matched.spec.groups,
            scopes: matched.spec.scopes,
        }))
    }
}

/// Thread-safe in-memory [`ApiTokenStore`] used by integration tests.
#[derive(Clone, Default)]
pub struct InMemoryApiTokenStore {
    tokens: Arc<RwLock<Vec<ApiTokenSpec>>>,
}

impl InMemoryApiTokenStore {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Inserts a pre-built token record directly (for testing expired or legacy tokens).
    pub fn insert_spec(&self, spec: ApiTokenSpec) {
        if let Ok(mut guard) = self.tokens.write() {
            guard.push(spec);
        }
    }
}

#[async_trait]
impl ApiTokenStore for InMemoryApiTokenStore {
    async fn list_for_subject(&self, subject: &str) -> Result<Vec<ApiTokenRecord>, StoreError> {
        let guard = self
            .tokens
            .read()
            .map_err(|_| StoreError::Internal("token store lock poisoned".to_string()))?;
        let mut records: Vec<ApiTokenRecord> = guard
            .iter()
            .filter(|spec| spec.subject == subject)
            .map(ApiTokenRecord::from)
            .collect();
        records.sort_by_key(|r| std::cmp::Reverse(r.created_at));
        Ok(records)
    }

    async fn create(&self, input: NewApiToken) -> Result<ApiTokenRecord, StoreError> {
        let spec = ApiTokenSpec {
            id: input.id,
            subject: input.subject,
            username: input.username,
            display_name: input.display_name,
            groups: input.groups,
            name: input.name,
            token_prefix: input.token_prefix,
            token_hash: input.token_hash,
            scopes: input.scopes,
            expires_at: input.expires_at,
            created_at: input.created_at,
            last_used_at: None,
        };
        let record = ApiTokenRecord::from(&spec);
        let mut guard = self
            .tokens
            .write()
            .map_err(|_| StoreError::Internal("token store lock poisoned".to_string()))?;
        guard.push(spec);
        Ok(record)
    }

    async fn revoke(&self, subject: &str, id: &str) -> Result<bool, StoreError> {
        let mut guard = self
            .tokens
            .write()
            .map_err(|_| StoreError::Internal("token store lock poisoned".to_string()))?;
        let before = guard.len();
        guard.retain(|spec| !(spec.subject == subject && spec.id == id));
        Ok(guard.len() < before)
    }

    async fn verify_hash(&self, token_hash: &str) -> Result<Option<ApiTokenIdentity>, StoreError> {
        let now = Utc::now();
        let mut guard = self
            .tokens
            .write()
            .map_err(|_| StoreError::Internal("token store lock poisoned".to_string()))?;
        let Some(matched) = guard.iter_mut().find(|spec| spec.token_hash == token_hash) else {
            return Ok(None);
        };
        if matched.expires_at.is_some_and(|exp| exp <= now) {
            return Ok(None);
        }
        matched.last_used_at = Some(now);
        Ok(Some(ApiTokenIdentity {
            subject: matched.subject.clone(),
            username: matched.username.clone(),
            display_name: matched.display_name.clone(),
            groups: matched.groups.clone(),
            scopes: matched.scopes.clone(),
        }))
    }
}

/// Bridges [`ApiTokenStore`] into `kronos_auth::ApiTokenVerifier`.
#[derive(Clone)]
pub struct KetoTokenVerifier {
    store: Arc<dyn ApiTokenStore>,
}

impl KetoTokenVerifier {
    #[must_use]
    pub fn new(store: Arc<dyn ApiTokenStore>) -> Self {
        Self { store }
    }
}

#[async_trait]
impl ApiTokenVerifier for KetoTokenVerifier {
    /// The kit hands over the Bearer token as sent; the store only knows its hash.
    async fn verify(&self, token: &str) -> anyhow::Result<Option<ApiTokenIdentity>> {
        self.store
            .verify_hash(&hash_api_token(token))
            .await
            .map_err(|err| anyhow::anyhow!("{err}"))
    }
}
