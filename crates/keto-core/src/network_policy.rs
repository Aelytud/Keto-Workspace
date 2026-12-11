use kube::CustomResource;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Reusable network egress profile for workspace Pods (`WorkspaceNetworkPolicy` CRD).
#[derive(CustomResource, Serialize, Deserialize, Clone, Debug, PartialEq, Eq, JsonSchema)]
#[kube(
    group = "keto.io",
    version = "v1alpha1",
    kind = "WorkspaceNetworkPolicy",
    plural = "workspacenetworkpolicies",
    shortname = "wsnp",
    namespaced,
    printcolumn(
        name = "Mode",
        type_ = "string",
        json_path = ".spec.mode",
        description = "Egress isolation mode"
    ),
    printcolumn(
        name = "AllowDNS",
        type_ = "boolean",
        json_path = ".spec.allowDns",
        description = "Whether cluster DNS egress is permitted"
    )
)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceNetworkPolicySpec {
    #[serde(default)]
    pub mode: NetworkPolicyMode,
    #[serde(default = "default_true")]
    pub allow_dns: bool,
    #[serde(default = "default_blocked_cidrs")]
    pub blocked_cidrs: Vec<String>,
    #[serde(default)]
    pub allowed_egress: Vec<CustomEgressRule>,
    /// In `CustomEgress` mode, whether general internet egress (excluding `blockedCidrs`) is also permitted.
    #[serde(default = "default_true")]
    pub allow_internet_in_custom_mode: bool,
}

fn default_true() -> bool {
    true
}

impl Default for WorkspaceNetworkPolicySpec {
    fn default() -> Self {
        Self {
            mode: NetworkPolicyMode::InternetOnly,
            allow_dns: true,
            blocked_cidrs: default_blocked_cidrs(),
            allowed_egress: Vec::new(),
            allow_internet_in_custom_mode: true,
        }
    }
}

/// Egress isolation mode for workspace Pods.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq, JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub enum NetworkPolicyMode {
    #[default]
    InternetOnly,
    CustomEgress,
    Airgapped,
}

/// Explicit CIDR and port allowance used by `CustomEgress` network policies.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CustomEgressRule {
    pub cidr: String,
    #[serde(default)]
    pub ports: Vec<PortSpec>,
}

/// Protocol and port tuple for `CustomEgressRule`.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PortSpec {
    #[serde(default = "default_tcp")]
    pub protocol: String,
    pub port: u16,
}

fn default_tcp() -> String {
    "TCP".to_string()
}

/// Standard private, CGNAT, cloud-metadata, and link-local CIDRs blocked by default in `InternetOnly` mode.
#[must_use]
pub fn default_blocked_cidrs() -> Vec<String> {
    vec![
        "10.0.0.0/8".to_string(),
        "172.16.0.0/12".to_string(),
        "192.168.0.0/16".to_string(),
        "100.64.0.0/10".to_string(),
        "169.254.169.254/32".to_string(),
        "fd00::/8".to_string(),
        "fe80::/10".to_string(),
    ]
}
