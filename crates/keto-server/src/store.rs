use std::collections::BTreeMap;
use std::future::ready;
use std::sync::Arc;

use async_trait::async_trait;
use futures::StreamExt;
use k8s_openapi::api::core::v1::{Node, Pod, Secret};
use k8s_openapi::apimachinery::pkg::apis::meta::v1::ObjectMeta;
use keto_core::{
    ANNOTATION_RESET_PVC, DesiredState, ShareGrant, Workspace, WorkspaceNetworkPolicy,
    WorkspacePhase, WorkspaceQuota, WorkspaceTemplate,
};
use kube::Client;
use kube::api::{Api, DeleteParams, ListParams, LogParams, Patch, PatchParams, PostParams};
use kube::runtime::watcher::{self, Event};
use thiserror::Error;
use tokio::sync::{RwLock, broadcast};
use tracing::warn;

/// Broadcast notification emitted whenever a `Workspace` CRD is created, updated, or deleted.
#[derive(Debug, Clone)]
pub struct WorkspaceUpdateEvent {
    pub workspace_id: String,
    pub workspace: Workspace,
    pub deleted: bool,
}

#[derive(Debug, Error)]
pub enum StoreError {
    #[error("resource not found: {0}")]
    NotFound(String),
    #[error("resource already exists: {0}")]
    AlreadyExists(String),
    #[error("kubernetes error: {0}")]
    Kube(#[from] kube::Error),
    #[error("internal store error: {0}")]
    Internal(String),
}

/// Abstract control-plane persistence layer over Kubernetes CRDs (or in-memory double for tests).
#[async_trait]
pub trait ControlPlaneStore: Send + Sync {
    async fn list_templates(&self) -> Result<Vec<WorkspaceTemplate>, StoreError>;
    async fn get_template(&self, name: &str) -> Result<Option<WorkspaceTemplate>, StoreError>;
    async fn upsert_template(
        &self,
        tpl: WorkspaceTemplate,
    ) -> Result<WorkspaceTemplate, StoreError>;
    async fn delete_template(&self, name: &str) -> Result<(), StoreError>;

    async fn list_workspaces(&self) -> Result<Vec<Workspace>, StoreError>;
    async fn get_workspace(&self, name: &str) -> Result<Option<Workspace>, StoreError>;
    async fn create_workspace(&self, ws: Workspace) -> Result<Workspace, StoreError>;
    async fn set_desired_state(
        &self,
        name: &str,
        desired_state: DesiredState,
        shares: Option<Vec<ShareGrant>>,
        extend_nonce: Option<String>,
    ) -> Result<Workspace, StoreError>;
    async fn set_shares(
        &self,
        name: &str,
        shares: Vec<ShareGrant>,
    ) -> Result<Workspace, StoreError>;
    async fn extend_workspace(
        &self,
        name: &str,
        resource_version: Option<String>,
        last_activity_at: chrono::DateTime<chrono::Utc>,
        idle_shutdown_at: chrono::DateTime<chrono::Utc>,
    ) -> Result<Workspace, StoreError>;
    async fn request_pvc_reset(&self, name: &str) -> Result<Workspace, StoreError>;
    /// Lets a stopped workspace start again, with another `choice` when one is given.
    async fn reset_workspace_for_start(
        &self,
        name: &str,
        choice: Option<&str>,
    ) -> Result<Workspace, StoreError>;
    async fn restart_workspace_pod(&self, name: &str) -> Result<(), StoreError>;
    async fn get_pod_logs(&self, pod_name: &str, tail_lines: i64) -> Result<String, StoreError>;
    async fn delete_workspace(&self, name: &str) -> Result<(), StoreError>;

    async fn list_quotas(&self) -> Result<Vec<WorkspaceQuota>, StoreError>;
    async fn get_quota(&self, name: &str) -> Result<Option<WorkspaceQuota>, StoreError>;
    async fn upsert_quota(&self, quota: WorkspaceQuota) -> Result<WorkspaceQuota, StoreError>;
    async fn delete_quota(&self, name: &str) -> Result<(), StoreError>;

    async fn list_network_policies(&self) -> Result<Vec<WorkspaceNetworkPolicy>, StoreError>;
    async fn get_network_policy(
        &self,
        name: &str,
    ) -> Result<Option<WorkspaceNetworkPolicy>, StoreError>;
    async fn upsert_network_policy(
        &self,
        np: WorkspaceNetworkPolicy,
    ) -> Result<WorkspaceNetworkPolicy, StoreError>;
    async fn delete_network_policy(&self, name: &str) -> Result<(), StoreError>;

    async fn list_nodes(&self) -> Result<Vec<Node>, StoreError>;
    async fn list_workspace_pods(&self) -> Result<Vec<Pod>, StoreError>;
    async fn get_selkies_master_token(
        &self,
        secret_name: &str,
    ) -> Result<Option<String>, StoreError>;

    fn subscribe_workspaces(&self) -> broadcast::Receiver<WorkspaceUpdateEvent>;
}

/// Kubernetes API-backed [`ControlPlaneStore`].
#[derive(Clone)]
pub struct KubeControlPlaneStore {
    client: Client,
    system_namespace: String,
    workspaces_namespace: String,
    events_tx: broadcast::Sender<WorkspaceUpdateEvent>,
}

impl KubeControlPlaneStore {
    #[must_use]
    pub fn spawn(client: Client, system_namespace: String, workspaces_namespace: String) -> Self {
        let (events_tx, _) = broadcast::channel(512);
        let tx = events_tx.clone();
        let ws_api: Api<Workspace> = Api::namespaced(client.clone(), &system_namespace);

        tokio::spawn(async move {
            use kube::runtime::WatchStreamExt as _;
            watcher::watcher(ws_api, watcher::Config::default())
                .default_backoff()
                .for_each(|res| {
                    match res {
                        Ok(Event::Apply(ws) | Event::InitApply(ws)) => {
                            if let Some(id) = ws.metadata.name.clone() {
                                let _ = tx.send(WorkspaceUpdateEvent {
                                    workspace_id: id,
                                    workspace: ws,
                                    deleted: false,
                                });
                            }
                        }
                        Ok(Event::Delete(ws)) => {
                            if let Some(id) = ws.metadata.name.clone() {
                                let _ = tx.send(WorkspaceUpdateEvent {
                                    workspace_id: id,
                                    workspace: ws,
                                    deleted: true,
                                });
                            }
                        }
                        Ok(Event::Init | Event::InitDone) => {}
                        Err(err) => {
                            warn!(error = %err, "workspace watch stream error in keto-server");
                        }
                    }
                    ready(())
                })
                .await;
        });

        Self {
            client,
            system_namespace,
            workspaces_namespace,
            events_tx,
        }
    }

    fn templates(&self) -> Api<WorkspaceTemplate> {
        Api::namespaced(self.client.clone(), &self.system_namespace)
    }

    fn workspaces(&self) -> Api<Workspace> {
        Api::namespaced(self.client.clone(), &self.system_namespace)
    }

    fn quotas(&self) -> Api<WorkspaceQuota> {
        Api::namespaced(self.client.clone(), &self.system_namespace)
    }

    fn network_policies(&self) -> Api<WorkspaceNetworkPolicy> {
        Api::namespaced(self.client.clone(), &self.system_namespace)
    }
}

#[async_trait]
impl ControlPlaneStore for KubeControlPlaneStore {
    async fn list_templates(&self) -> Result<Vec<WorkspaceTemplate>, StoreError> {
        Ok(self.templates().list(&ListParams::default()).await?.items)
    }

    async fn get_template(&self, name: &str) -> Result<Option<WorkspaceTemplate>, StoreError> {
        Ok(self.templates().get_opt(name).await?)
    }

    async fn upsert_template(
        &self,
        mut tpl: WorkspaceTemplate,
    ) -> Result<WorkspaceTemplate, StoreError> {
        let name = tpl
            .metadata
            .name
            .clone()
            .ok_or_else(|| StoreError::Internal("template metadata.name required".into()))?;
        sanitize_ssa_metadata(&mut tpl.metadata, &self.system_namespace);
        Ok(self
            .templates()
            .patch(
                &name,
                &PatchParams::apply("keto-server").force(),
                &Patch::Apply(&tpl),
            )
            .await?)
    }

    async fn delete_template(&self, name: &str) -> Result<(), StoreError> {
        match self
            .templates()
            .delete(name, &DeleteParams::default())
            .await
        {
            Ok(_) => Ok(()),
            Err(kube::Error::Api(ae)) if ae.code == 404 => Err(StoreError::NotFound(name.into())),
            Err(e) => Err(e.into()),
        }
    }

    async fn list_workspaces(&self) -> Result<Vec<Workspace>, StoreError> {
        Ok(self.workspaces().list(&ListParams::default()).await?.items)
    }

    async fn get_workspace(&self, name: &str) -> Result<Option<Workspace>, StoreError> {
        Ok(self.workspaces().get_opt(name).await?)
    }

    async fn create_workspace(&self, mut ws: Workspace) -> Result<Workspace, StoreError> {
        ws.metadata.namespace = Some(self.system_namespace.clone());
        Ok(self
            .workspaces()
            .create(&PostParams::default(), &ws)
            .await?)
    }

    async fn set_desired_state(
        &self,
        name: &str,
        desired_state: DesiredState,
        shares: Option<Vec<ShareGrant>>,
        extend_nonce: Option<String>,
    ) -> Result<Workspace, StoreError> {
        let mut spec = serde_json::Map::new();
        spec.insert(
            "desiredState".to_string(),
            serde_json::to_value(desired_state).map_err(|e| StoreError::Internal(e.to_string()))?,
        );
        if let Some(s) = shares {
            spec.insert(
                "shares".to_string(),
                serde_json::to_value(s).map_err(|e| StoreError::Internal(e.to_string()))?,
            );
        }
        if let Some(nonce) = extend_nonce {
            spec.insert("extendNonce".to_string(), serde_json::Value::String(nonce));
        }
        let patch = serde_json::json!({ "spec": spec });
        Ok(self
            .workspaces()
            .patch(name, &PatchParams::default(), &Patch::Merge(&patch))
            .await?)
    }

    async fn set_shares(
        &self,
        name: &str,
        shares: Vec<ShareGrant>,
    ) -> Result<Workspace, StoreError> {
        let patch = serde_json::json!({
            "spec": { "shares": shares }
        });
        Ok(self
            .workspaces()
            .patch(name, &PatchParams::default(), &Patch::Merge(&patch))
            .await?)
    }

    async fn extend_workspace(
        &self,
        name: &str,
        resource_version: Option<String>,
        last_activity_at: chrono::DateTime<chrono::Utc>,
        idle_shutdown_at: chrono::DateTime<chrono::Utc>,
    ) -> Result<Workspace, StoreError> {
        // One conditional status write. A simultaneous stop invalidates this snapshot.
        let status_patch = serde_json::json!({
            "metadata": { "resourceVersion": resource_version },
            "status": {
                "lastActivityAt": last_activity_at,
                "idleShutdownAt": idle_shutdown_at,
            }
        });
        Ok(self
            .workspaces()
            .patch_status(name, &PatchParams::default(), &Patch::Merge(&status_patch))
            .await?)
    }

    async fn request_pvc_reset(&self, name: &str) -> Result<Workspace, StoreError> {
        let patch = serde_json::json!({
            "metadata": {
                "annotations": {
                    ANNOTATION_RESET_PVC: "true"
                }
            }
        });
        Ok(self
            .workspaces()
            .patch(name, &PatchParams::default(), &Patch::Merge(&patch))
            .await?)
    }

    async fn reset_workspace_for_start(
        &self,
        name: &str,
        choice: Option<&str>,
    ) -> Result<Workspace, StoreError> {
        let mut spec_patch = serde_json::json!({
            "spec": { "desiredState": "Running" }
        });
        if let Some(choice) = choice {
            spec_patch["spec"]["choice"] = choice.into();
        }
        self.workspaces()
            .patch(name, &PatchParams::default(), &Patch::Merge(&spec_patch))
            .await?;

        let status_patch = serde_json::json!({
            "status": {
                "phase": "Pending",
                "startedAt": null,
                "readyAt": null,
                "podName": null,
                "serviceName": null,
                "secretName": null,
                "lastActivityAt": null,
                "proxyConnections": null,
                "activeConnections": 0,
                "idleShutdownAt": null
            }
        });
        Ok(self
            .workspaces()
            .patch_status(name, &PatchParams::default(), &Patch::Merge(&status_patch))
            .await?)
    }

    async fn restart_workspace_pod(&self, name: &str) -> Result<(), StoreError> {
        let pods: Api<Pod> = Api::namespaced(self.client.clone(), &self.workspaces_namespace);
        match pods.delete(name, &DeleteParams::default()).await {
            Ok(_) => Ok(()),
            Err(kube::Error::Api(ae)) if ae.code == 404 => Ok(()),
            Err(err) => Err(err.into()),
        }
    }

    async fn get_pod_logs(&self, pod_name: &str, tail_lines: i64) -> Result<String, StoreError> {
        let pods: Api<Pod> = Api::namespaced(self.client.clone(), &self.workspaces_namespace);
        let lp = LogParams {
            tail_lines: Some(tail_lines.clamp(1, 2000)),
            container: Some("workspace".to_string()),
            ..Default::default()
        };
        match pods.logs(pod_name, &lp).await {
            Ok(logs) => Ok(logs),
            Err(kube::Error::Api(ae)) if ae.code == 404 => {
                Err(StoreError::NotFound(format!("Pod '{pod_name}' not found")))
            }
            Err(err) => Err(err.into()),
        }
    }

    async fn delete_workspace(&self, name: &str) -> Result<(), StoreError> {
        match self
            .workspaces()
            .delete(name, &DeleteParams::default())
            .await
        {
            Ok(_) => Ok(()),
            Err(kube::Error::Api(ae)) if ae.code == 404 => Err(StoreError::NotFound(name.into())),
            Err(e) => Err(e.into()),
        }
    }

    async fn list_quotas(&self) -> Result<Vec<WorkspaceQuota>, StoreError> {
        Ok(self.quotas().list(&ListParams::default()).await?.items)
    }

    async fn get_quota(&self, name: &str) -> Result<Option<WorkspaceQuota>, StoreError> {
        Ok(self.quotas().get_opt(name).await?)
    }

    async fn upsert_quota(&self, mut quota: WorkspaceQuota) -> Result<WorkspaceQuota, StoreError> {
        let name = quota
            .metadata
            .name
            .clone()
            .ok_or_else(|| StoreError::Internal("quota metadata.name required".into()))?;
        sanitize_ssa_metadata(&mut quota.metadata, &self.system_namespace);
        Ok(self
            .quotas()
            .patch(
                &name,
                &PatchParams::apply("keto-server").force(),
                &Patch::Apply(&quota),
            )
            .await?)
    }

    async fn delete_quota(&self, name: &str) -> Result<(), StoreError> {
        match self.quotas().delete(name, &DeleteParams::default()).await {
            Ok(_) => Ok(()),
            Err(kube::Error::Api(ae)) if ae.code == 404 => Err(StoreError::NotFound(name.into())),
            Err(e) => Err(e.into()),
        }
    }

    async fn list_network_policies(&self) -> Result<Vec<WorkspaceNetworkPolicy>, StoreError> {
        Ok(self
            .network_policies()
            .list(&ListParams::default())
            .await?
            .items)
    }

    async fn get_network_policy(
        &self,
        name: &str,
    ) -> Result<Option<WorkspaceNetworkPolicy>, StoreError> {
        Ok(self.network_policies().get_opt(name).await?)
    }

    async fn upsert_network_policy(
        &self,
        mut np: WorkspaceNetworkPolicy,
    ) -> Result<WorkspaceNetworkPolicy, StoreError> {
        let name =
            np.metadata.name.clone().ok_or_else(|| {
                StoreError::Internal("networkPolicy metadata.name required".into())
            })?;
        sanitize_ssa_metadata(&mut np.metadata, &self.system_namespace);
        Ok(self
            .network_policies()
            .patch(
                &name,
                &PatchParams::apply("keto-server").force(),
                &Patch::Apply(&np),
            )
            .await?)
    }

    async fn delete_network_policy(&self, name: &str) -> Result<(), StoreError> {
        match self
            .network_policies()
            .delete(name, &DeleteParams::default())
            .await
        {
            Ok(_) => Ok(()),
            Err(kube::Error::Api(ae)) if ae.code == 404 => Err(StoreError::NotFound(name.into())),
            Err(e) => Err(e.into()),
        }
    }

    async fn list_nodes(&self) -> Result<Vec<Node>, StoreError> {
        let api: Api<Node> = Api::all(self.client.clone());
        Ok(api.list(&ListParams::default()).await?.items)
    }

    async fn list_workspace_pods(&self) -> Result<Vec<Pod>, StoreError> {
        let all_api: Api<Pod> = Api::all(self.client.clone());
        match all_api.list(&ListParams::default()).await {
            Ok(list) => Ok(list.items),
            Err(kube::Error::Api(ae)) if ae.code == 403 => {
                let ns_api: Api<Pod> =
                    Api::namespaced(self.client.clone(), &self.workspaces_namespace);
                Ok(ns_api.list(&ListParams::default()).await?.items)
            }
            Err(err) => Err(err.into()),
        }
    }

    async fn get_selkies_master_token(
        &self,
        secret_name: &str,
    ) -> Result<Option<String>, StoreError> {
        let api: Api<Secret> = Api::namespaced(self.client.clone(), &self.workspaces_namespace);
        let Some(sec) = api.get_opt(secret_name).await? else {
            return Ok(None);
        };
        if let Some(sd) = sec.string_data
            && let Some(tok) = sd.get("SELKIES_MASTER_TOKEN")
        {
            return Ok(Some(tok.clone()));
        }
        if let Some(data) = sec.data
            && let Some(bytes) = data.get("SELKIES_MASTER_TOKEN")
            && let Ok(s) = std::str::from_utf8(&bytes.0)
        {
            return Ok(Some(s.to_string()));
        }
        Ok(None)
    }

    fn subscribe_workspaces(&self) -> broadcast::Receiver<WorkspaceUpdateEvent> {
        self.events_tx.subscribe()
    }
}

fn sanitize_ssa_metadata(meta: &mut ObjectMeta, namespace: &str) {
    meta.namespace = Some(namespace.to_string());
    meta.resource_version = None;
    meta.uid = None;
    meta.creation_timestamp = None;
    meta.generation = None;
    meta.managed_fields = None;
}

/// Thread-safe in-memory [`ControlPlaneStore`] for unit and integration tests.
#[derive(Clone)]
pub struct InMemoryControlPlaneStore {
    inner: Arc<RwLock<MemoryState>>,
    events_tx: broadcast::Sender<WorkspaceUpdateEvent>,
}

#[derive(Default)]
struct MemoryState {
    templates: BTreeMap<String, WorkspaceTemplate>,
    workspaces: BTreeMap<String, Workspace>,
    quotas: BTreeMap<String, WorkspaceQuota>,
    network_policies: BTreeMap<String, WorkspaceNetworkPolicy>,
    nodes: Vec<Node>,
    pods: Vec<Pod>,
    master_tokens: BTreeMap<String, String>,
}

impl Default for InMemoryControlPlaneStore {
    fn default() -> Self {
        Self::new()
    }
}

impl InMemoryControlPlaneStore {
    #[must_use]
    pub fn new() -> Self {
        let (events_tx, _) = broadcast::channel(256);
        Self {
            inner: Arc::new(RwLock::new(MemoryState::default())),
            events_tx,
        }
    }

    pub async fn set_cluster_state(&self, nodes: Vec<Node>, pods: Vec<Pod>) {
        let mut g = self.inner.write().await;
        g.nodes = nodes;
        g.pods = pods;
    }

    pub async fn set_workspace_status(
        &self,
        name: &str,
        status: keto_core::WorkspaceStatus,
    ) -> Result<(), StoreError> {
        let mut g = self.inner.write().await;
        let ws = g
            .workspaces
            .get_mut(name)
            .ok_or_else(|| StoreError::NotFound(name.into()))?;
        ws.status = Some(status);
        let _ = self.events_tx.send(WorkspaceUpdateEvent {
            workspace_id: name.to_string(),
            workspace: ws.clone(),
            deleted: false,
        });
        Ok(())
    }
}

#[async_trait]
impl ControlPlaneStore for InMemoryControlPlaneStore {
    async fn list_templates(&self) -> Result<Vec<WorkspaceTemplate>, StoreError> {
        Ok(self
            .inner
            .read()
            .await
            .templates
            .values()
            .cloned()
            .collect())
    }

    async fn get_template(&self, name: &str) -> Result<Option<WorkspaceTemplate>, StoreError> {
        Ok(self.inner.read().await.templates.get(name).cloned())
    }

    async fn upsert_template(
        &self,
        tpl: WorkspaceTemplate,
    ) -> Result<WorkspaceTemplate, StoreError> {
        let name = tpl
            .metadata
            .name
            .clone()
            .ok_or_else(|| StoreError::Internal("template name required".into()))?;
        self.inner.write().await.templates.insert(name, tpl.clone());
        Ok(tpl)
    }

    async fn delete_template(&self, name: &str) -> Result<(), StoreError> {
        self.inner
            .write()
            .await
            .templates
            .remove(name)
            .map(|_| ())
            .ok_or_else(|| StoreError::NotFound(name.into()))
    }

    async fn list_workspaces(&self) -> Result<Vec<Workspace>, StoreError> {
        Ok(self
            .inner
            .read()
            .await
            .workspaces
            .values()
            .cloned()
            .collect())
    }

    async fn get_workspace(&self, name: &str) -> Result<Option<Workspace>, StoreError> {
        Ok(self.inner.read().await.workspaces.get(name).cloned())
    }

    async fn create_workspace(&self, ws: Workspace) -> Result<Workspace, StoreError> {
        let name = ws
            .metadata
            .name
            .clone()
            .ok_or_else(|| StoreError::Internal("workspace name required".into()))?;
        let mut g = self.inner.write().await;
        if g.workspaces.contains_key(&name) {
            return Err(StoreError::AlreadyExists(name));
        }
        g.workspaces.insert(name.clone(), ws.clone());
        let _ = self.events_tx.send(WorkspaceUpdateEvent {
            workspace_id: name,
            workspace: ws.clone(),
            deleted: false,
        });
        Ok(ws)
    }

    async fn set_desired_state(
        &self,
        name: &str,
        desired_state: DesiredState,
        shares: Option<Vec<ShareGrant>>,
        extend_nonce: Option<String>,
    ) -> Result<Workspace, StoreError> {
        let mut g = self.inner.write().await;
        let ws = g
            .workspaces
            .get_mut(name)
            .ok_or_else(|| StoreError::NotFound(name.into()))?;
        ws.spec.desired_state = desired_state;
        if let Some(s) = shares {
            ws.spec.shares = s;
        }
        if let Some(n) = extend_nonce {
            ws.spec.extend_nonce = Some(n);
        }
        let cloned = ws.clone();
        let _ = self.events_tx.send(WorkspaceUpdateEvent {
            workspace_id: name.to_string(),
            workspace: cloned.clone(),
            deleted: false,
        });
        Ok(cloned)
    }

    async fn set_shares(
        &self,
        name: &str,
        shares: Vec<ShareGrant>,
    ) -> Result<Workspace, StoreError> {
        let mut g = self.inner.write().await;
        let ws = g
            .workspaces
            .get_mut(name)
            .ok_or_else(|| StoreError::NotFound(name.into()))?;
        ws.spec.shares = shares;
        let cloned = ws.clone();
        let _ = self.events_tx.send(WorkspaceUpdateEvent {
            workspace_id: name.to_string(),
            workspace: cloned.clone(),
            deleted: false,
        });
        Ok(cloned)
    }

    async fn extend_workspace(
        &self,
        name: &str,
        resource_version: Option<String>,
        last_activity_at: chrono::DateTime<chrono::Utc>,
        idle_shutdown_at: chrono::DateTime<chrono::Utc>,
    ) -> Result<Workspace, StoreError> {
        let mut g = self.inner.write().await;
        let ws = g
            .workspaces
            .get_mut(name)
            .ok_or_else(|| StoreError::NotFound(name.into()))?;
        if ws.metadata.resource_version != resource_version
            || ws.spec.desired_state == DesiredState::Stopped
        {
            return Err(StoreError::Internal(
                "Workspace changed during extension".into(),
            ));
        }
        let status = ws.status.get_or_insert_with(Default::default);
        status.last_activity_at = Some(last_activity_at);
        status.idle_shutdown_at = Some(idle_shutdown_at);
        let cloned = ws.clone();
        let _ = self.events_tx.send(WorkspaceUpdateEvent {
            workspace_id: name.to_string(),
            workspace: cloned.clone(),
            deleted: false,
        });
        Ok(cloned)
    }

    async fn request_pvc_reset(&self, name: &str) -> Result<Workspace, StoreError> {
        let mut g = self.inner.write().await;
        let ws = g
            .workspaces
            .get_mut(name)
            .ok_or_else(|| StoreError::NotFound(name.into()))?;
        ws.metadata
            .annotations
            .get_or_insert_with(BTreeMap::new)
            .insert(ANNOTATION_RESET_PVC.to_string(), "true".to_string());
        let cloned = ws.clone();
        let _ = self.events_tx.send(WorkspaceUpdateEvent {
            workspace_id: name.to_string(),
            workspace: cloned.clone(),
            deleted: false,
        });
        Ok(cloned)
    }

    async fn reset_workspace_for_start(
        &self,
        name: &str,
        choice: Option<&str>,
    ) -> Result<Workspace, StoreError> {
        let mut g = self.inner.write().await;
        let ws = g
            .workspaces
            .get_mut(name)
            .ok_or_else(|| StoreError::NotFound(name.into()))?;
        ws.spec.desired_state = DesiredState::Running;
        if let Some(choice) = choice {
            ws.spec.choice = Some(choice.to_string());
        }
        let status = ws.status.get_or_insert_with(Default::default);
        status.phase = WorkspacePhase::Pending;
        status.started_at = None;
        status.ready_at = None;
        status.pod_name = None;
        status.service_name = None;
        status.secret_name = None;
        status.last_activity_at = None;
        status.proxy_connections.clear();
        status.active_connections = 0;
        status.idle_shutdown_at = None;
        let cloned = ws.clone();
        let _ = self.events_tx.send(WorkspaceUpdateEvent {
            workspace_id: name.to_string(),
            workspace: cloned.clone(),
            deleted: false,
        });
        Ok(cloned)
    }

    async fn restart_workspace_pod(&self, name: &str) -> Result<(), StoreError> {
        let g = self.inner.read().await;
        if !g.workspaces.contains_key(name) {
            return Err(StoreError::NotFound(name.into()));
        }
        Ok(())
    }

    async fn get_pod_logs(&self, _pod_name: &str, _tail_lines: i64) -> Result<String, StoreError> {
        Ok(String::new())
    }

    async fn delete_workspace(&self, name: &str) -> Result<(), StoreError> {
        let removed = self
            .inner
            .write()
            .await
            .workspaces
            .remove(name)
            .ok_or_else(|| StoreError::NotFound(name.into()))?;
        let _ = self.events_tx.send(WorkspaceUpdateEvent {
            workspace_id: name.to_string(),
            workspace: removed,
            deleted: true,
        });
        Ok(())
    }

    async fn list_quotas(&self) -> Result<Vec<WorkspaceQuota>, StoreError> {
        Ok(self.inner.read().await.quotas.values().cloned().collect())
    }

    async fn get_quota(&self, name: &str) -> Result<Option<WorkspaceQuota>, StoreError> {
        Ok(self.inner.read().await.quotas.get(name).cloned())
    }

    async fn upsert_quota(&self, quota: WorkspaceQuota) -> Result<WorkspaceQuota, StoreError> {
        let name = quota
            .metadata
            .name
            .clone()
            .ok_or_else(|| StoreError::Internal("quota name required".into()))?;
        self.inner.write().await.quotas.insert(name, quota.clone());
        Ok(quota)
    }

    async fn delete_quota(&self, name: &str) -> Result<(), StoreError> {
        self.inner
            .write()
            .await
            .quotas
            .remove(name)
            .map(|_| ())
            .ok_or_else(|| StoreError::NotFound(name.into()))
    }

    async fn list_network_policies(&self) -> Result<Vec<WorkspaceNetworkPolicy>, StoreError> {
        Ok(self
            .inner
            .read()
            .await
            .network_policies
            .values()
            .cloned()
            .collect())
    }

    async fn get_network_policy(
        &self,
        name: &str,
    ) -> Result<Option<WorkspaceNetworkPolicy>, StoreError> {
        Ok(self.inner.read().await.network_policies.get(name).cloned())
    }

    async fn upsert_network_policy(
        &self,
        np: WorkspaceNetworkPolicy,
    ) -> Result<WorkspaceNetworkPolicy, StoreError> {
        let name = np
            .metadata
            .name
            .clone()
            .ok_or_else(|| StoreError::Internal("networkPolicy name required".into()))?;
        self.inner
            .write()
            .await
            .network_policies
            .insert(name, np.clone());
        Ok(np)
    }

    async fn delete_network_policy(&self, name: &str) -> Result<(), StoreError> {
        self.inner
            .write()
            .await
            .network_policies
            .remove(name)
            .map(|_| ())
            .ok_or_else(|| StoreError::NotFound(name.into()))
    }

    async fn list_nodes(&self) -> Result<Vec<Node>, StoreError> {
        Ok(self.inner.read().await.nodes.clone())
    }

    async fn list_workspace_pods(&self) -> Result<Vec<Pod>, StoreError> {
        Ok(self.inner.read().await.pods.clone())
    }

    async fn get_selkies_master_token(
        &self,
        secret_name: &str,
    ) -> Result<Option<String>, StoreError> {
        Ok(self
            .inner
            .read()
            .await
            .master_tokens
            .get(secret_name)
            .cloned())
    }

    fn subscribe_workspaces(&self) -> broadcast::Receiver<WorkspaceUpdateEvent> {
        self.events_tx.subscribe()
    }
}
