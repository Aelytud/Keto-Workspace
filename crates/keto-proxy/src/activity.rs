use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use dashmap::DashMap;
use keto_crds::Workspace;
use kube::Client;
use kube::api::{Api, Patch, PatchParams};
use metrics::gauge;
use tracing::warn;

/// Persists debounced connection counts and `lastActivityAt` back onto `Workspace` status.
#[async_trait]
pub trait ActivityReporter: Send + Sync {
    async fn report(
        &self,
        workspace_id: &str,
        active_connections: u32,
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
        _active_connections: u32,
        _last_activity_at: DateTime<Utc>,
    ) -> anyhow::Result<()> {
        Ok(())
    }
}

/// Kubernetes API reporter patching `workspaces/status` (`activeConnections`, `lastActivityAt`).
pub struct KubeActivityReporter {
    ws_api: Api<Workspace>,
}

impl KubeActivityReporter {
    #[must_use]
    pub fn new(client: Client, system_namespace: &str) -> Self {
        Self {
            ws_api: Api::namespaced(client, system_namespace),
        }
    }
}

#[async_trait]
impl ActivityReporter for KubeActivityReporter {
    async fn report(
        &self,
        workspace_id: &str,
        active_connections: u32,
        last_activity_at: DateTime<Utc>,
    ) -> anyhow::Result<()> {
        let patch = serde_json::json!({
            "status": {
                "activeConnections": active_connections,
                "lastActivityAt": last_activity_at,
            }
        });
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
                s.last_activity_at = now;
                s.dirty = true;
            })
            .or_insert(WorkspaceActivityState {
                connections: 1,
                last_activity_at: now,
                dirty: true,
            });
        self.update_total_gauge();
        ConnectionGuard {
            tracker: self.clone(),
            workspace_id: workspace_id.to_string(),
        }
    }

    /// Records HTTP/stream activity without incrementing connection counts.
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
                last_activity_at: now,
                dirty: true,
            });
    }

    /// Returns the current in-memory active connection count for `workspace_id`.
    #[must_use]
    pub fn active_connections(&self, workspace_id: &str) -> u32 {
        self.states.get(workspace_id).map_or(0, |s| s.connections)
    }

    /// Flushes all dirty activity updates to `reporter`.
    pub async fn flush_dirty(&self, reporter: &dyn ActivityReporter) {
        let mut to_flush = Vec::new();
        for mut entry in self.states.iter_mut() {
            if entry.dirty {
                entry.dirty = false;
                to_flush.push((
                    entry.key().clone(),
                    entry.connections,
                    entry.last_activity_at,
                ));
            }
        }

        for (ws_id, conns, ts) in to_flush {
            if let Err(err) = reporter.report(&ws_id, conns, ts).await {
                warn!(workspace = %ws_id, error = %err, "failed to report workspace activity");
                if let Some(mut entry) = self.states.get_mut(&ws_id) {
                    entry.dirty = true;
                }
            }
        }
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
            entry.last_activity_at = now;
            entry.dirty = true;
        }
        self.tracker.update_total_gauge();
    }
}
