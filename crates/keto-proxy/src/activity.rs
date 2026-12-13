use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use dashmap::DashMap;
use keto_core::{Workspace, sanitize_k8s_name};
use kube::Client;
use kube::api::{Api, Patch, PatchParams};
use metrics::gauge;
use tracing::warn;

const STALE_ACTIVITY_SECS: i64 = 600;

/// Persists debounced per-replica connection counts and `lastActivityAt` back onto `Workspace` status.
#[async_trait]
pub trait ActivityReporter: Send + Sync {
    async fn report(
        &self,
        workspace_id: &str,
        active_connections: Option<u32>,
        last_activity_at: DateTime<Utc>,
    ) -> anyhow::Result<()>;
}

/// No-op activity reporter useful when running standalone unit tests.
#[derive(Default)]
pub struct NoopActivityReporter;

#[async_trait]
impl ActivityReporter for NoopActivityReporter {
    async fn report(
        &self,
        _workspace_id: &str,
        _active_connections: Option<u32>,
        _last_activity_at: DateTime<Utc>,
    ) -> anyhow::Result<()> {
        Ok(())
    }
}

/// Kubernetes API reporter patching `workspaces/status` (`proxyConnections.<replica>`, `lastActivityAt`).
pub struct KubeActivityReporter {
    ws_api: Api<Workspace>,
    replica_id: String,
}

impl KubeActivityReporter {
    #[must_use]
    pub fn new(client: Client, system_namespace: &str) -> Self {
        let raw_id = std::env::var("POD_NAME")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .or_else(|| {
                std::env::var("HOSTNAME")
                    .ok()
                    .filter(|s| !s.trim().is_empty())
            })
            .unwrap_or_else(|| format!("proxy-{}", std::process::id()));
        Self {
            ws_api: Api::namespaced(client, system_namespace),
            replica_id: sanitize_k8s_name(&raw_id),
        }
    }
}

#[async_trait]
impl ActivityReporter for KubeActivityReporter {
    async fn report(
        &self,
        workspace_id: &str,
        active_connections: Option<u32>,
        last_activity_at: DateTime<Utc>,
    ) -> anyhow::Result<()> {
        let patch = if let Some(conns) = active_connections {
            serde_json::json!({
                "status": {
                    "proxyConnections": {
                        self.replica_id.as_str(): conns,
                    },
                    "lastActivityAt": last_activity_at,
                }
            })
        } else {
            serde_json::json!({
                "status": {
                    "lastActivityAt": last_activity_at,
                }
            })
        };
        match self
            .ws_api
            .patch_status(workspace_id, &PatchParams::default(), &Patch::Merge(&patch))
            .await
        {
            Ok(_) => Ok(()),
            Err(kube::Error::Api(ae)) if ae.code == 404 => Ok(()),
            Err(err) => Err(err.into()),
        }
    }
}

#[derive(Debug, Clone)]
struct WorkspaceActivityState {
    connections: u32,
    connections_dirty: bool,
    last_activity_at: DateTime<Utc>,
    dirty: bool,
}

/// In-memory tracker for active WebSocket stream connections and debounced activity timestamps.
#[derive(Clone, Default)]
pub struct ActivityTracker {
    states: Arc<DashMap<String, WorkspaceActivityState>>,
}

impl ActivityTracker {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Increments the active WebSocket count for `workspace_id` and returns a RAII guard.
    #[must_use]
    pub fn connect(&self, workspace_id: &str) -> ConnectionGuard {
        let now = Utc::now();
        self.states
            .entry(workspace_id.to_string())
            .and_modify(|s| {
                s.connections = s.connections.saturating_add(1);
                s.connections_dirty = true;
                s.last_activity_at = now;
                s.dirty = true;
            })
            .or_insert(WorkspaceActivityState {
                connections: 1,
                connections_dirty: true,
                last_activity_at: now,
                dirty: true,
            });
        self.update_total_gauge();
        ConnectionGuard {
            tracker: self.clone(),
            workspace_id: workspace_id.to_string(),
        }
    }

    /// Records HTTP/stream activity without clobbering other replicas' active connection counts.
    pub fn touch(&self, workspace_id: &str) {
        let now = Utc::now();
        self.states
            .entry(workspace_id.to_string())
            .and_modify(|s| {
                s.last_activity_at = now;
                s.dirty = true;
            })
            .or_insert(WorkspaceActivityState {
                connections: 0,
                connections_dirty: false,
                last_activity_at: now,
                dirty: true,
            });
    }

    /// Returns the current in-memory active connection count for `workspace_id`.
    #[must_use]
    pub fn active_connections(&self, workspace_id: &str) -> u32 {
        self.states.get(workspace_id).map_or(0, |s| s.connections)
    }

    /// Flushes all dirty activity updates to `reporter` and evicts stale idle entries.
    pub async fn flush_dirty(&self, reporter: &dyn ActivityReporter) {
        let mut to_flush = Vec::new();
        for mut entry in self.states.iter_mut() {
            if entry.dirty {
                entry.dirty = false;
                let conn_opt = entry.connections_dirty.then_some(entry.connections);
                entry.connections_dirty = false;
                to_flush.push((entry.key().clone(), conn_opt, entry.last_activity_at));
            }
        }

        for (ws_id, conn_opt, ts) in to_flush {
            if let Err(err) = reporter.report(&ws_id, conn_opt, ts).await {
                warn!(workspace = %ws_id, error = %err, "failed to report workspace activity");
                if let Some(mut entry) = self.states.get_mut(&ws_id) {
                    entry.dirty = true;
                    if conn_opt.is_some() {
                        entry.connections_dirty = true;
                    }
                }
            }
        }

        let cutoff = Utc::now() - chrono::Duration::seconds(STALE_ACTIVITY_SECS);
        self.states
            .retain(|_, s| s.connections > 0 || s.dirty || s.last_activity_at > cutoff);
    }

    /// Runs a background loop periodically flushing dirty workspace activity states.
    pub async fn run_flush_loop(self, reporter: Arc<dyn ActivityReporter>, interval: Duration) {
        let mut ticker = tokio::time::interval(interval.max(Duration::from_secs(1)));
        loop {
            ticker.tick().await;
            self.flush_dirty(reporter.as_ref()).await;
        }
    }

    fn update_total_gauge(&self) {
        let total: u32 = self.states.iter().map(|e| e.connections).sum();
        gauge!("keto_proxy_active_websockets").set(f64::from(total));
    }
}

/// RAII guard decrementing `activeConnections` automatically when a WebSocket stream closes.
pub struct ConnectionGuard {
    tracker: ActivityTracker,
    workspace_id: String,
}

impl Drop for ConnectionGuard {
    fn drop(&mut self) {
        let now = Utc::now();
        if let Some(mut entry) = self.tracker.states.get_mut(&self.workspace_id) {
            entry.connections = entry.connections.saturating_sub(1);
            entry.connections_dirty = true;
            entry.last_activity_at = now;
            entry.dirty = true;
        }
        self.tracker.update_total_gauge();
    }
}
