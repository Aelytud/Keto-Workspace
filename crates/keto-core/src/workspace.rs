use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use kube::CustomResource;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::guest::GuestPass;

/// Concrete workspace instance owned by a user (`Workspace` CRD).
// kube_derive emits spans for repeated `printcolumn(type_ = "string")` attributes.
#[allow(clippy::duplicated_attributes)]
#[derive(CustomResource, Serialize, Deserialize, Clone, Debug, PartialEq, Eq, JsonSchema)]
#[kube(
    group = "keto.io",
    version = "v1alpha1",
    kind = "Workspace",
    plural = "workspaces",
    shortname = "ws",
    status = "WorkspaceStatus",
    namespaced,
    printcolumn(
        name = "Owner",
        type_ = "string",
        json_path = ".spec.owner.username",
        description = "Workspace owner"
    ),
    printcolumn(
        name = "Template",
        type_ = "string",
        json_path = ".spec.templateRef",
        description = "Referenced WorkspaceTemplate"
    ),
    printcolumn(
        name = "Desired",
        type_ = "string",
        json_path = ".spec.desiredState",
        description = "Desired workspace state"
    ),
    printcolumn(
        name = "Phase",
        type_ = "string",
        json_path = ".status.phase",
        description = "Current lifecycle phase"
    ),
    printcolumn(
        name = "Connections",
        type_ = "integer",
        json_path = ".status.activeConnections",
        description = "Active stream connections"
    ),
    printcolumn(
        name = "Age",
        type_ = "date",
        json_path = ".metadata.creationTimestamp",
        description = "Creation timestamp"
    )
)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceSpec {
    pub template_ref: String,
    pub owner: WorkspaceOwner,
    #[serde(default)]
    pub desired_state: DesiredState,
    #[serde(default)]
    pub ephemeral: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pvc_name: Option<String>,
    #[serde(default)]
    pub shares: Vec<ShareGrant>,
    /// Monotonic token updated when a user extends an expiring session.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extend_nonce: Option<String>,
    /// What the person picked from the template's `choices` for this start.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub choice: Option<String>,
    /// Set when the owner is a guest without an account.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub guest: Option<GuestPass>,
}

impl WorkspaceSpec {
    /// Whether the invitation of its guest is over.
    #[must_use]
    pub fn guest_expired(&self, now: DateTime<Utc>) -> bool {
        self.guest.as_ref().is_some_and(|g| g.expires_at <= now)
    }
}

/// Owner identity for a workspace instance.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceOwner {
    pub uid: String,
    pub username: String,
}

impl WorkspaceOwner {
    /// The name only counts without a uid: it may be given to someone else later.
    #[must_use]
    pub fn is(&self, uid: &str, username: &str) -> bool {
        if self.uid.is_empty() {
            self.username == username
        } else {
            self.uid == uid
        }
    }
}

/// Desired execution state of a workspace.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq, JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub enum DesiredState {
    #[default]
    Running,
    Stopped,
}

/// Time-limited session share grant attached to a workspace.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ShareGrant {
    pub id: String,
    pub role: ShareRole,
    pub created_by: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub created_at: Option<DateTime<Utc>>,
    pub expires_at: DateTime<Utc>,
    #[serde(default)]
    pub allowed_users: Vec<String>,
}

/// Collaboration role for a share grant.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub enum ShareRole {
    Viewer,
    Controller,
}

/// Live lifecycle state of a workspace stored in the `/status` subresource.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceStatus {
    #[serde(default)]
    pub phase: WorkspacePhase,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pod_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub service_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub secret_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub node_name: Option<String>,
    #[serde(default)]
    pub active_connections: u32,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub proxy_connections: BTreeMap<String, u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_activity_at: Option<DateTime<Utc>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub idle_shutdown_at: Option<DateTime<Utc>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub started_at: Option<DateTime<Utc>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ready_at: Option<DateTime<Utc>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub observed_generation: Option<i64>,
    #[serde(default)]
    pub conditions: Vec<WorkspaceCondition>,
    #[serde(default)]
    pub recent_events: Vec<WorkspaceEvent>,
}

/// Observed lifecycle phase of a workspace.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq, JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub enum WorkspacePhase {
    #[default]
    Pending,
    PullingImage,
    Starting,
    Ready,
    Stopping,
    Stopped,
    Failed,
}

/// Standard condition entry on `WorkspaceStatus`.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceCondition {
    #[serde(rename = "type")]
    pub type_: String,
    pub status: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_transition_time: Option<DateTime<Utc>>,
}

/// Forwarded Kubernetes event relevant to the workspace boot or runtime lifecycle.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceEvent {
    pub timestamp: DateTime<Utc>,
    pub reason: String,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub event_type: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reused_username_does_not_inherit_a_workspace() {
        let owner = |uid: &str| WorkspaceOwner {
            uid: uid.into(),
            username: "alex".into(),
        };
        assert!(owner("1").is("1", "renamed"));
        assert!(!owner("1").is("2", "alex"));
        assert!(owner("").is("2", "alex"));
        assert!(!owner("").is("2", "sam"));
    }
}
