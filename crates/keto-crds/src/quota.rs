use kube::CustomResource;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Resource and session quota policy (`WorkspaceQuota` CRD).
///
/// Precedence hierarchy when multiple policies match: `User > Group > Default`.
// kube_derive emits spans for repeated `printcolumn(type_ = ...)` attributes.
#[allow(clippy::duplicated_attributes)]
#[derive(CustomResource, Serialize, Deserialize, Clone, Debug, PartialEq, Eq, JsonSchema)]
#[kube(
    group = "keto.io",
    version = "v1alpha1",
    kind = "WorkspaceQuota",
    plural = "workspacequotas",
    shortname = "wsq",
    namespaced,
    printcolumn(
        name = "Scope",
        type_ = "string",
        json_path = ".spec.scope.type",
        description = "Quota scope type (Default, Group, User)"
    ),
    printcolumn(
        name = "Subject",
        type_ = "string",
        json_path = ".spec.scope.subject",
        description = "Target user or group name"
    ),
    printcolumn(
        name = "MaxWorkspaces",
        type_ = "integer",
        json_path = ".spec.limits.maxConcurrentWorkspaces",
        description = "Maximum concurrent workspaces"
    ),
    printcolumn(
        name = "MaxGPU",
        type_ = "integer",
        json_path = ".spec.limits.maxTotalGpu",
        description = "Maximum GPUs"
    )
)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceQuotaSpec {
    pub scope: QuotaScope,
    pub limits: QuotaLimits,
}

/// Scope matching rule for a `WorkspaceQuota`.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct QuotaScope {
    #[serde(rename = "type")]
    pub scope_type: QuotaScopeType,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subject: Option<String>,
}

/// Quota precedence level.
#[derive(
    Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, JsonSchema,
)]
#[serde(rename_all = "PascalCase")]
pub enum QuotaScopeType {
    Default = 0,
    Group = 1,
    User = 2,
}

/// Enforceable workspace and cluster resource caps.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct QuotaLimits {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_concurrent_workspaces: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_persistent_workspaces: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_total_cpu: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_total_memory: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_total_gpu: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_total_storage: Option<String>,
}
