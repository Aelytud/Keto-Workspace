use std::collections::BTreeMap;

use kube::CustomResource;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Launchable desktop or application template (`WorkspaceTemplate` CRD).
// kube_derive emits spans for repeated `printcolumn(type_ = "string")` attributes.
#[allow(clippy::duplicated_attributes)]
#[derive(CustomResource, Serialize, Deserialize, Clone, Debug, PartialEq, JsonSchema)]
#[kube(
    group = "keto.io",
    version = "v1alpha1",
    kind = "WorkspaceTemplate",
    plural = "workspacetemplates",
    shortname = "wst",
    namespaced,
    printcolumn(
        name = "Category",
        type_ = "string",
        json_path = ".spec.category",
        description = "Catalog category"
    ),
    printcolumn(
        name = "Mode",
        type_ = "string",
        json_path = ".spec.persistence.mode",
        description = "Persistence mode (ephemeral or persistent)"
    ),
    printcolumn(
        name = "Prepull",
        type_ = "boolean",
        json_path = ".spec.prepull",
        description = "Whether the image is prepulled on cluster nodes"
    ),
    printcolumn(
        name = "Image",
        type_ = "string",
        json_path = ".spec.container.image",
        description = "Container image"
    )
)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceTemplateSpec {
    pub display_name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default = "default_category")]
    pub category: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub sort_order: i32,
    pub container: ContainerSpec,
    #[serde(default)]
    pub selkies: SelkiesSpec,
    #[serde(default)]
    pub persistence: PersistenceSpec,
    pub resources: WorkspaceResourcesSpec,
    #[serde(default)]
    pub prepull: bool,
    #[serde(default)]
    pub lifecycle: LifecycleSpec,
    #[serde(default)]
    pub access: AccessSpec,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub network_policy_ref: Option<String>,
    /// Annotations for the workspace Pod, e.g. an additional network for Multus.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub pod_annotations: BTreeMap<String, String>,
    /// Existing claims mounted next to the home, e.g. shared data.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub volumes: Vec<ExtraVolumeSpec>,
    /// What people pick from before the start, e.g. the version of a game; the app reads it from `KETO_CHOICE`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub choices: Vec<ChoiceSpec>,
}

/// One entry of the choice before the start.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ChoiceSpec {
    /// Handed to the app as `KETO_CHOICE`.
    pub id: String,
    pub name: String,
    /// Entries with the same group stand together below its name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

fn default_category() -> String {
    "General".to_string()
}

impl WorkspaceTemplateSpec {
    /// Whether `id` is one of the template's choices.
    #[must_use]
    pub fn offers(&self, id: &str) -> bool {
        self.choices.iter().any(|c| c.id == id)
    }

    /// Checks whether a principal is allowed to see and launch this template.
    /// Principals with `templates.manage` or `workspaces.manage` bypass `allowedGroups`.
    #[must_use]
    pub fn allows_principal_with_manage(
        &self,
        uid: &str,
        username: &str,
        groups: &[String],
        can_manage: bool,
    ) -> bool {
        if can_manage {
            return true;
        }
        self.allows_principal(uid, username, groups)
    }

    /// Checks whether a principal with `uid`, `username`, and `groups` is allowed to see and launch this template.
    #[must_use]
    pub fn allows_principal(&self, uid: &str, username: &str, groups: &[String]) -> bool {
        let no_restrictions =
            self.access.allowed_groups.is_empty() && self.access.allowed_users.is_empty();
        if no_restrictions {
            return false;
        }

        if self
            .access
            .allowed_users
            .iter()
            .any(|u| u == username || u == uid)
        {
            return true;
        }

        groups
            .iter()
            .any(|g| self.access.allowed_groups.iter().any(|ag| ag == g))
    }

    /// Returns whether multiple concurrent workspace instances of this template are permitted per user.
    #[must_use]
    pub fn allows_multiple_instances(&self) -> bool {
        self.lifecycle.allow_multiple_instances
    }
}

/// Container configuration for a workspace Pod.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ContainerSpec {
    pub image: String,
    #[serde(default = "default_pull_policy")]
    pub image_pull_policy: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub image_pull_secrets: Vec<String>,
    #[serde(default = "default_shm_size")]
    pub shm_size: String,
    #[serde(default)]
    pub command: Vec<String>,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub env: Vec<EnvVarSpec>,
    #[serde(default)]
    pub security: ContainerSecuritySpec,
}

fn default_pull_policy() -> String {
    "IfNotPresent".to_string()
}

fn default_shm_size() -> String {
    "1Gi".to_string()
}

/// Preset security profile applied to workspace containers.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum SecurityPreset {
    #[default]
    Custom,
    S6Desktop,
    NonRoot,
}

/// Security context overrides for containers requiring specific Linux capabilities (e.g. s6-overlay).
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ContainerSecuritySpec {
    #[serde(default)]
    pub preset: SecurityPreset,
    #[serde(default)]
    pub allow_privilege_escalation: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run_as_non_root: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run_as_user: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run_as_group: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fs_group: Option<i64>,
    #[serde(default)]
    pub add_capabilities: Vec<String>,
}

/// Plain environment variable entry.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct EnvVarSpec {
    pub name: String,
    pub value: String,
}

/// Selkies 2.x streaming configuration.
#[allow(clippy::struct_excessive_bools)]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct SelkiesSpec {
    #[serde(default = "default_selkies_port")]
    pub port: u16,
    #[serde(default)]
    pub token_mode: bool,
    #[serde(default)]
    pub webrtc_enabled: bool,
    #[serde(default = "default_codec")]
    pub default_codec: String,
    #[serde(default = "default_true")]
    pub multi_monitor: bool,
    #[serde(default)]
    pub upstream_tls: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub readiness_http_path: Option<String>,
    #[serde(default)]
    pub liveness_probe_enabled: bool,
}

impl Default for SelkiesSpec {
    fn default() -> Self {
        Self {
            port: default_selkies_port(),
            token_mode: false,
            webrtc_enabled: false,
            default_codec: default_codec(),
            multi_monitor: true,
            upstream_tls: false,
            readiness_http_path: None,
            liveness_probe_enabled: false,
        }
    }
}

fn default_selkies_port() -> u16 {
    3000
}

fn default_codec() -> String {
    "h264".to_string()
}

fn default_true() -> bool {
    true
}

/// Workspace storage persistence configuration.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PersistenceSpec {
    #[serde(default)]
    pub mode: PersistenceMode,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub storage_class_name: Option<String>,
    #[serde(default = "default_pvc_size")]
    pub size: String,
    #[serde(default = "default_mount_path")]
    pub mount_path: String,
    #[serde(default)]
    pub allow_user_reset: bool,
}

impl Default for PersistenceSpec {
    fn default() -> Self {
        Self {
            mode: PersistenceMode::Ephemeral,
            storage_class_name: None,
            size: default_pvc_size(),
            mount_path: default_mount_path(),
            allow_user_reset: false,
        }
    }
}

fn default_pvc_size() -> String {
    "10Gi".to_string()
}

fn default_mount_path() -> String {
    "/config".to_string()
}

/// Existing `PersistentVolumeClaim` of the workspaces namespace, mounted into every workspace of a template.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ExtraVolumeSpec {
    pub claim_name: String,
    pub mount_path: String,
    #[serde(default = "default_true")]
    pub read_only: bool,
}

/// Storage persistence mode.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum PersistenceMode {
    #[default]
    Ephemeral,
    Persistent,
}

/// Compute, GPU, and scheduling configuration for a template.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceResourcesSpec {
    pub requests: ResourceQuantities,
    pub limits: ResourceQuantities,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gpu: Option<GpuSpec>,
    #[serde(default)]
    pub node_selector: BTreeMap<String, String>,
    #[serde(default)]
    pub tolerations: Vec<TolerationSpec>,
    /// `RuntimeClass` of the Pod, e.g. `nvidia`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub runtime_class_name: Option<String>,
}

/// CPU and memory resource quantities.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ResourceQuantities {
    pub cpu: String,
    pub memory: String,
}

/// Generic Kubernetes extended GPU resource requirement.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct GpuSpec {
    pub resource_name: String,
    #[serde(default = "default_gpu_count")]
    pub count: u32,
}

fn default_gpu_count() -> u32 {
    1
}

/// Kubernetes Pod toleration configuration.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct TolerationSpec {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub operator: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effect: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub toleration_seconds: Option<i64>,
}

/// Session lifecycle and timeout settings.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct LifecycleSpec {
    #[serde(default = "default_idle_timeout")]
    pub idle_timeout: String,
    #[serde(default = "default_idle_warning_before")]
    pub idle_warning_before: String,
    #[serde(default = "default_max_duration")]
    pub max_duration: String,
    #[serde(default = "default_startup_timeout")]
    pub startup_timeout: String,
    #[serde(default)]
    pub allow_multiple_instances: bool,
}

impl Default for LifecycleSpec {
    fn default() -> Self {
        Self {
            idle_timeout: default_idle_timeout(),
            idle_warning_before: default_idle_warning_before(),
            max_duration: default_max_duration(),
            startup_timeout: default_startup_timeout(),
            allow_multiple_instances: false,
        }
    }
}

fn default_idle_timeout() -> String {
    "30m".to_string()
}

fn default_idle_warning_before() -> String {
    "5m".to_string()
}

fn default_max_duration() -> String {
    "12h".to_string()
}

fn default_startup_timeout() -> String {
    "3m".to_string()
}

/// Group and user access allowlists for a template.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct AccessSpec {
    #[serde(default)]
    pub allowed_groups: Vec<String>,
    #[serde(default)]
    pub allowed_users: Vec<String>,
    /// Everyone who may use the template may also invite guests without an account.
    #[serde(default)]
    pub guest_invites: bool,
}
