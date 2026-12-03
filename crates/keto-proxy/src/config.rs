use keto_auth::AuthConfig;
use serde::{Deserialize, Serialize};

/// Stream URL routing mode in `keto-proxy`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RoutingMode {
    #[default]
    Both,
    Subdomain,
    Path,
}

/// Configuration for the authenticating HTTP and WebSocket stream proxy (`keto-proxy`).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ProxyConfig {
    pub bind_addr: String,
    pub metrics_bind: String,
    pub system_namespace: String,
    pub workspaces_namespace: String,
    pub routing_mode: RoutingMode,
    /// Base domain used in subdomain routing mode (`<workspace-id>.ws.<domain>`).
    pub stream_base_domain: String,
    pub activity_flush_interval_secs: u64,
    pub auth: AuthConfig,
}

impl Default for ProxyConfig {
    fn default() -> Self {
        Self {
            bind_addr: "0.0.0.0:8081".to_string(),
            metrics_bind: "0.0.0.0:9092".to_string(),
            system_namespace: keto_crds::DEFAULT_SYSTEM_NAMESPACE.to_string(),
            workspaces_namespace: keto_crds::DEFAULT_WORKSPACES_NAMESPACE.to_string(),
            routing_mode: RoutingMode::Both,
            stream_base_domain: "ws.keto.local".to_string(),
            activity_flush_interval_secs: 5,
            auth: AuthConfig::default(),
        }
    }
}
