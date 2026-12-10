use kube::CustomResource;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Fine-grained Keto RBAC permission group (`AccessGroup` CRD), matched 1:1 with Authentik groups.
#[derive(CustomResource, Serialize, Deserialize, Clone, Debug, PartialEq, Eq, JsonSchema)]
#[kube(
    group = "keto.io",
    version = "v1alpha1",
    kind = "AccessGroup",
    namespaced,
    shortname = "kag"
)]
#[serde(rename_all = "camelCase")]
pub struct AccessGroupSpec {
    /// Authentik group name matched 1:1 (defaults to `metadata.name` when omitted).
    #[serde(default)]
    pub group_name: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub permissions: Vec<String>,
    #[serde(default)]
    pub builtin: bool,
    #[serde(default)]
    pub auto_discovered: bool,
}
