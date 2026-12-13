use std::collections::BTreeMap;
use std::future::ready;
use std::sync::Arc;

use async_trait::async_trait;
use dashmap::DashMap;
use futures::StreamExt;
use k8s_openapi::api::core::v1::{Secret, Service};
use keto_core::{LABEL_WORKSPACE, Workspace};
use kube::runtime::reflector::{self, Store};
use kube::runtime::{WatchStreamExt, watcher};
use kube::{Api, Client};
use tracing::warn;

/// Per-session credentials fetched from the workspace Secret in `keto-workspaces`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpstreamCredentials {
    Basic { username: String, password: String },
    TokenMode { master_token: String },
    None,
}

/// Resolved upstream target and metadata for a workspace.
#[derive(Debug, Clone)]
pub struct CachedWorkspace {
    pub workspace: Workspace,
    pub upstream_http_base: String,
    pub upstream_ws_base: String,
    pub credentials: UpstreamCredentials,
}

/// Lookup abstraction over active workspaces (Kubernetes watch cache or in-memory test double).
#[async_trait]
pub trait WorkspaceLookup: Send + Sync {
    async fn get(&self, workspace_id: &str) -> Option<CachedWorkspace>;
}

/// In-memory lookup table for unit and integration tests.
#[derive(Clone, Default)]
pub struct InMemoryWorkspaceCache {
    entries: Arc<DashMap<String, CachedWorkspace>>,
}

impl InMemoryWorkspaceCache {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn insert(&self, workspace_id: impl Into<String>, entry: CachedWorkspace) {
        self.entries.insert(workspace_id.into(), entry);
    }

    pub fn remove(&self, workspace_id: &str) {
        self.entries.remove(workspace_id);
    }
}

#[async_trait]
impl WorkspaceLookup for InMemoryWorkspaceCache {
    async fn get(&self, workspace_id: &str) -> Option<CachedWorkspace> {
        self.entries.get(workspace_id).map(|e| e.value().clone())
    }
}

/// Kubernetes reflector-backed in-memory cache of Workspaces, Services, and per-session Secrets.
#[derive(Clone)]
pub struct KubeWorkspaceCache {
    workspaces: Store<Workspace>,
    services: Store<Service>,
    secrets: Store<Secret>,
    system_namespace: String,
    workspaces_namespace: String,
}

impl KubeWorkspaceCache {
    /// Starts background reflector watch streams and returns a queryable cache handle.
    #[must_use]
    pub fn spawn(client: Client, system_namespace: String, workspaces_namespace: String) -> Self {
        let ws_api: Api<Workspace> = Api::namespaced(client.clone(), &system_namespace);
        let svc_api: Api<Service> = Api::namespaced(client.clone(), &workspaces_namespace);
        let sec_api: Api<Secret> = Api::namespaced(client, &workspaces_namespace);

        let (ws_store, ws_writer) = reflector::store();
        let (svc_store, svc_writer) = reflector::store();
        let (sec_store, sec_writer) = reflector::store();

        tokio::spawn(async move {
            reflector::reflector(ws_writer, watcher(ws_api, watcher::Config::default()))
                .default_backoff()
                .for_each(|res| {
                    if let Err(err) = res {
                        warn!(error = %err, "workspace reflector stream error");
                    }
                    ready(())
                })
                .await;
        });

        let svc_filter = watcher::Config::default().labels(LABEL_WORKSPACE);
        tokio::spawn(async move {
            reflector::reflector(svc_writer, watcher(svc_api, svc_filter))
                .default_backoff()
                .for_each(|res| {
                    if let Err(err) = res {
                        warn!(error = %err, "service reflector stream error");
                    }
                    ready(())
                })
                .await;
        });

        let sec_filter = watcher::Config::default().labels(LABEL_WORKSPACE);
        tokio::spawn(async move {
            reflector::reflector(sec_writer, watcher(sec_api, sec_filter))
                .default_backoff()
                .for_each(|res| {
                    if let Err(err) = res {
                        warn!(error = %err, "secret reflector stream error");
                    }
                    ready(())
                })
                .await;
        });

        Self {
            workspaces: ws_store,
            services: svc_store,
            secrets: sec_store,
            system_namespace,
            workspaces_namespace,
        }
    }

    /// Waits until the initial reflector list completes (best effort for readiness probes).
    pub async fn wait_until_ready(&self) {
        let _ = self.workspaces.wait_until_ready().await;
        let _ = self.services.wait_until_ready().await;
        let _ = self.secrets.wait_until_ready().await;
    }
}

#[async_trait]
impl WorkspaceLookup for KubeWorkspaceCache {
    async fn get(&self, workspace_id: &str) -> Option<CachedWorkspace> {
        let ws_ref = reflector::ObjectRef::new(workspace_id).within(&self.system_namespace);
        let ws = self.workspaces.get(&ws_ref)?.as_ref().clone();

        let status = ws.status.as_ref();
        let svc_name = status
            .and_then(|s| s.service_name.as_deref())
            .unwrap_or(workspace_id);
        let svc_ref = reflector::ObjectRef::new(svc_name).within(&self.workspaces_namespace);
        let svc = self.services.get(&svc_ref);
        let port = svc
            .as_ref()
            .and_then(|s| s.spec.as_ref()?.ports.as_ref()?.first().map(|p| p.port))
            .unwrap_or(3000);
        let upstream_tls = svc.as_ref().is_some_and(|s| {
            s.metadata
                .annotations
                .as_ref()
                .and_then(|a| a.get("keto.io/upstream-tls"))
                .is_some_and(|v| v == "true")
        });

        let host = format!(
            "{svc_name}.{}.svc.cluster.local:{port}",
            self.workspaces_namespace
        );
        let (http_scheme, ws_scheme) = if upstream_tls {
            ("https", "wss")
        } else {
            ("http", "ws")
        };
        let upstream_http_base = format!("{http_scheme}://{host}");
        let upstream_ws_base = format!("{ws_scheme}://{host}");

        let secret_name = status
            .and_then(|s| s.secret_name.clone())
            .unwrap_or_else(|| format!("{workspace_id}-session"));
        let sec_ref = reflector::ObjectRef::new(&secret_name).within(&self.workspaces_namespace);
        let credentials = self
            .secrets
            .get(&sec_ref)
            .map_or(UpstreamCredentials::None, |sec| {
                parse_credentials(sec.as_ref())
            });

        Some(CachedWorkspace {
            workspace: ws,
            upstream_http_base,
            upstream_ws_base,
            credentials,
        })
    }
}

fn parse_credentials(secret: &Secret) -> UpstreamCredentials {
    let mut map: BTreeMap<String, String> = secret.string_data.clone().unwrap_or_default();
    if let Some(data) = &secret.data {
        for (k, v) in data {
            if let Ok(s) = std::str::from_utf8(&v.0) {
                map.entry(k.clone()).or_insert_with(|| s.to_string());
            }
        }
    }

    if let Some(master_token) = map.get("SELKIES_MASTER_TOKEN").filter(|s| !s.is_empty()) {
        return UpstreamCredentials::TokenMode {
            master_token: master_token.clone(),
        };
    }

    if let (Some(username), Some(password)) = (map.get("CUSTOM_USER"), map.get("PASSWORD")) {
        return UpstreamCredentials::Basic {
            username: username.clone(),
            password: password.clone(),
        };
    }

    UpstreamCredentials::None
}
