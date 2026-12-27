//! What a person chose for themselves, kept on the server so that it holds on every device.

use std::collections::BTreeMap;

use async_trait::async_trait;
use k8s_openapi::api::core::v1::ConfigMap;
use k8s_openapi::apimachinery::pkg::apis::meta::v1::ObjectMeta;
use kronos_auth::hash_api_token;
use kube::Client;
use kube::api::{Api, Patch, PatchParams, PostParams};
use serde::{Deserialize, Serialize};
use serde_json::json;
use tokio::sync::RwLock;

use crate::StoreError;

const CONFIGMAP_NAME: &str = "keto-preferences";

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct Preferences {
    /// The button of a session stays away until the pointer is at the edge of the screen.
    pub hide_controls: bool,
    /// Pictures per second, delay and data rate stand in the corner of a session.
    pub show_stats: bool,
}

#[async_trait]
pub trait PreferencesStore: Send + Sync {
    /// The defaults for whoever never chose anything.
    async fn get(&self, subject: &str) -> Result<Preferences, StoreError>;
    async fn save(&self, subject: &str, preferences: &Preferences) -> Result<(), StoreError>;
}

#[derive(Default)]
pub struct InMemoryPreferencesStore {
    inner: RwLock<BTreeMap<String, Preferences>>,
}

#[async_trait]
impl PreferencesStore for InMemoryPreferencesStore {
    async fn get(&self, subject: &str) -> Result<Preferences, StoreError> {
        let saved = self.inner.read().await.get(subject).cloned();
        Ok(saved.unwrap_or_default())
    }

    async fn save(&self, subject: &str, preferences: &Preferences) -> Result<(), StoreError> {
        let mut saved = self.inner.write().await;
        saved.insert(subject.to_string(), preferences.clone());
        Ok(())
    }
}

/// One `ConfigMap` with an entry per person. Nothing is cached: another replica may have written.
pub struct KubePreferencesStore {
    api: Api<ConfigMap>,
}

impl KubePreferencesStore {
    #[must_use]
    pub fn new(client: Client, system_namespace: &str) -> Self {
        Self {
            api: Api::namespaced(client, system_namespace),
        }
    }
}

/// A subject may hold characters that are not allowed in a key.
fn key_of(subject: &str) -> String {
    hash_api_token(subject).chars().take(32).collect()
}

#[async_trait]
impl PreferencesStore for KubePreferencesStore {
    async fn get(&self, subject: &str) -> Result<Preferences, StoreError> {
        let map = self.api.get_opt(CONFIGMAP_NAME).await?;
        Ok(map
            .and_then(|m| m.data)
            .and_then(|d| serde_json::from_str(d.get(&key_of(subject))?).ok())
            .unwrap_or_default())
    }

    async fn save(&self, subject: &str, preferences: &Preferences) -> Result<(), StoreError> {
        // Defaults need no entry; `null` removes it.
        let entry = if *preferences == Preferences::default() {
            None
        } else {
            let text = serde_json::to_string(preferences)
                .map_err(|e| StoreError::Internal(format!("failed to encode preferences: {e}")))?;
            Some(text)
        };
        let empty = ConfigMap {
            metadata: ObjectMeta {
                name: Some(CONFIGMAP_NAME.to_string()),
                ..Default::default()
            },
            ..Default::default()
        };
        match self.api.create(&PostParams::default(), &empty).await {
            Ok(_) => {}
            Err(kube::Error::Api(e)) if e.code == 409 => {}
            Err(e) => return Err(e.into()),
        }
        let patch = json!({ "data": { key_of(subject): entry } });
        self.api
            .patch(
                CONFIGMAP_NAME,
                &PatchParams::default(),
                &Patch::Merge(&patch),
            )
            .await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_fits_into_a_config_map() {
        let key = key_of("oidc|someone@example.org/ü");
        assert_eq!(key.len(), 32);
        assert!(key.chars().all(|c| c.is_ascii_alphanumeric()));
        assert_ne!(key, key_of("someone else"));
    }
}
