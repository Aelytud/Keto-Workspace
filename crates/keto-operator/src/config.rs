use serde::{Deserialize, Serialize};

/// Configuration for WebRTC / TURN relay integration passed to WebRTC-enabled workspace Pods.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct WebRtcConfig {
    pub enabled: bool,
    pub turn_server: Option<String>,
    pub turn_port: u16,
    pub turn_protocol: String,
    pub turn_username: Option<String>,
    pub turn_shared_secret: Option<String>,
}

impl Default for WebRtcConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            turn_server: None,
            turn_port: 3478,
            turn_protocol: "udp".to_string(),
            turn_username: None,
            turn_shared_secret: None,
        }
    }
}

/// Optional Kubernetes Lease-based leader election for HA operator deployments.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct LeaderElectionConfig {
    pub enabled: bool,
    pub lease_name: String,
    pub identity: Option<String>,
    pub lease_duration_secs: i32,
    pub renew_interval_secs: u64,
}

impl Default for LeaderElectionConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            lease_name: "keto-operator-leader".to_string(),
            identity: None,
            lease_duration_secs: 30,
            renew_interval_secs: 10,
        }
    }
}

/// Configuration for the Kubernetes workspace operator (`keto-operator`).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct OperatorConfig {
    pub system_namespace: String,
    pub workspaces_namespace: String,
    pub metrics_bind: String,
    pub reconcile_interval_secs: u64,
    pub prepull_enabled: bool,
    pub prepull_pause_image: String,
    pub webrtc: WebRtcConfig,
    pub leader_election: LeaderElectionConfig,
}

impl Default for OperatorConfig {
    fn default() -> Self {
        Self {
            system_namespace: keto_crds::DEFAULT_SYSTEM_NAMESPACE.to_string(),
            workspaces_namespace: keto_crds::DEFAULT_WORKSPACES_NAMESPACE.to_string(),
            metrics_bind: "0.0.0.0:9091".to_string(),
            reconcile_interval_secs: 30,
            prepull_enabled: true,
            prepull_pause_image: "registry.k8s.io/pause:3.10".to_string(),
            webrtc: WebRtcConfig::default(),
            leader_election: LeaderElectionConfig::default(),
        }
    }
}
