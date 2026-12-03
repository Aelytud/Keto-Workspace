use std::path::Path;

use anyhow::Context;
use keto_auth::{AuthConfig, AuthMode};
use keto_operator::OperatorConfig;
use keto_proxy::{ProxyConfig, RoutingMode};
use keto_server::{ServerConfig, StreamRoutingMode};
use serde::{Deserialize, Serialize};

use crate::telemetry::LogFormat;

/// Unified configuration schema for `keto` across all roles (`operator`, `server`, `proxy`, `all`).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct KetoConfig {
    pub log_format: LogFormat,
    pub log_level: String,
    pub system_namespace: String,
    pub workspaces_namespace: String,
    pub auth: AuthConfig,
    pub operator: OperatorConfig,
    pub server: ServerConfig,
    pub proxy: ProxyConfig,
}

impl KetoConfig {
    /// Loads optional YAML configuration and applies `KETO_*` environment variable overrides.
    pub fn load(path: Option<&Path>) -> anyhow::Result<Self> {
        let mut cfg = if let Some(p) = path {
            let raw = std::fs::read_to_string(p)
                .with_context(|| format!("failed to read config file {}", p.display()))?;
            serde_yaml_ng::from_str::<Self>(&raw)
                .with_context(|| format!("failed to parse config file {}", p.display()))?
        } else {
            Self::default()
        };

        if cfg.log_level.is_empty() {
            cfg.log_level = "info".to_string();
        }
        if cfg.system_namespace.is_empty() {
            cfg.system_namespace = keto_crds::DEFAULT_SYSTEM_NAMESPACE.to_string();
        }
        if cfg.workspaces_namespace.is_empty() {
            cfg.workspaces_namespace = keto_crds::DEFAULT_WORKSPACES_NAMESPACE.to_string();
        }

        if let Ok(val) = std::env::var("KETO_LOG_FORMAT") {
            cfg.log_format = match val.to_ascii_lowercase().as_str() {
                "pretty" => LogFormat::Pretty,
                _ => LogFormat::Json,
            };
        }
        if let Ok(val) = std::env::var("KETO_LOG_LEVEL")
            && !val.is_empty()
        {
            cfg.log_level = val;
        }
        if let Ok(val) = std::env::var("KETO_SYSTEM_NAMESPACE")
            && !val.is_empty()
        {
            cfg.system_namespace = val;
        }
        if let Ok(val) = std::env::var("KETO_WORKSPACES_NAMESPACE")
            && !val.is_empty()
        {
            cfg.workspaces_namespace = val;
        }

        // Propagate shared namespaces
        cfg.operator.system_namespace = cfg.system_namespace.clone();
        cfg.operator.workspaces_namespace = cfg.workspaces_namespace.clone();
        cfg.server.system_namespace = cfg.system_namespace.clone();
        cfg.server.workspaces_namespace = cfg.workspaces_namespace.clone();
        cfg.proxy.system_namespace = cfg.system_namespace.clone();
        cfg.proxy.workspaces_namespace = cfg.workspaces_namespace.clone();

        // Auth env overrides
        if let Ok(mode) = std::env::var("KETO_AUTH_MODE") {
            cfg.auth.mode = match mode.to_ascii_lowercase().as_str() {
                "oidc" => AuthMode::Oidc,
                "dev" => AuthMode::Dev,
                _ => AuthMode::TrustedProxy,
            };
        }
        if let Ok(cidrs) = std::env::var("KETO_TRUSTED_PROXY_CIDRS")
            && !cidrs.trim().is_empty()
        {
            cfg.auth.trusted_proxy.trusted_cidrs = cidrs
                .split(',')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToString::to_string)
                .collect();
        }
        if let Ok(val) = std::env::var("KETO_PROXY_SHARED_SECRET_HEADER")
            && !val.is_empty()
        {
            cfg.auth.trusted_proxy.shared_secret_header = Some(val);
        }
        if let Ok(val) = std::env::var("KETO_PROXY_SHARED_SECRET")
            && !val.is_empty()
        {
            cfg.auth.trusted_proxy.shared_secret_value = Some(val);
        }
        if let Ok(val) = std::env::var("KETO_ADMIN_GROUPS")
            && !val.trim().is_empty()
        {
            cfg.auth.admin_groups = val
                .split(',')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToString::to_string)
                .collect();
        }
        if let Ok(val) = std::env::var("KETO_SESSION_SECRET")
            && !val.is_empty()
        {
            cfg.auth.session_secret = Some(val);
        }
        if let Ok(val) = std::env::var("KETO_OIDC_ISSUER_URL")
            && !val.is_empty()
        {
            cfg.auth.oidc.issuer_url = val;
        }
        if let Ok(val) = std::env::var("KETO_OIDC_CLIENT_ID")
            && !val.is_empty()
        {
            cfg.auth.oidc.client_id = val;
        }
        if let Ok(val) = std::env::var("KETO_OIDC_CLIENT_SECRET")
            && !val.is_empty()
        {
            cfg.auth.oidc.client_secret = Some(val);
        }
        if let Ok(val) = std::env::var("KETO_OIDC_REDIRECT_URL")
            && !val.is_empty()
        {
            cfg.auth.oidc.redirect_url = val;
        }
        if let Ok(val) = std::env::var("KETO_COOKIE_SECURE") {
            cfg.auth.cookie_secure = val != "false" && val != "0";
        }
        if let Ok(val) = std::env::var("KETO_COOKIE_DOMAIN")
            && !val.is_empty()
        {
            cfg.auth.cookie_domain = Some(val);
        }

        // Bind & routing env overrides
        if let Ok(val) = std::env::var("KETO_SERVER_BIND")
            && !val.is_empty()
        {
            cfg.server.bind_addr = val;
        }
        if let Ok(val) = std::env::var("KETO_PROXY_BIND")
            && !val.is_empty()
        {
            cfg.proxy.bind_addr = val;
        }
        if let Ok(val) = std::env::var("KETO_PROXY_METRICS_BIND")
            && !val.is_empty()
        {
            cfg.proxy.metrics_bind = val;
        }
        if let Ok(val) = std::env::var("KETO_OPERATOR_METRICS_BIND")
            && !val.is_empty()
        {
            cfg.operator.metrics_bind = val;
        }
        if let Ok(val) = std::env::var("KETO_PUBLIC_BASE_URL")
            && !val.is_empty()
        {
            cfg.server.public_base_url = val;
        }
        if let Ok(val) = std::env::var("KETO_PROXY_PUBLIC_BASE_URL")
            && !val.is_empty()
        {
            cfg.server.proxy_public_base_url = val;
        }
        if let Ok(val) = std::env::var("KETO_STREAM_BASE_DOMAIN")
            && !val.is_empty()
        {
            cfg.server.stream_base_domain = val.clone();
            cfg.proxy.stream_base_domain = val;
        }
        if let Ok(val) = std::env::var("KETO_STREAM_SCHEME")
            && !val.is_empty()
        {
            cfg.server.stream_scheme = val;
        }
        if let Ok(val) = std::env::var("KETO_STREAM_ROUTING_MODE") {
            match val.to_ascii_lowercase().as_str() {
                "path" => {
                    cfg.server.stream_routing_mode = StreamRoutingMode::Path;
                    cfg.proxy.routing_mode = RoutingMode::Both;
                }
                "subdomain" => {
                    cfg.server.stream_routing_mode = StreamRoutingMode::Subdomain;
                    cfg.proxy.routing_mode = RoutingMode::Both;
                }
                _ => {}
            }
        }
        if let Ok(val) = std::env::var("KETO_CORS_ORIGINS")
            && !val.trim().is_empty()
        {
            cfg.server.cors_origins = val
                .split(',')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToString::to_string)
                .collect();
        }

        // WebRTC / TURN overrides
        if let Ok(val) = std::env::var("KETO_WEBRTC_ENABLED") {
            cfg.operator.webrtc.enabled = val == "true" || val == "1";
        }
        if let Ok(val) = std::env::var("KETO_WEBRTC_TURN_SERVER")
            && !val.is_empty()
        {
            cfg.operator.webrtc.turn_server = Some(val);
        }
        if let Ok(val) = std::env::var("KETO_WEBRTC_TURN_PORT")
            && let Ok(port) = val.parse::<u16>()
        {
            cfg.operator.webrtc.turn_port = port;
        }
        if let Ok(val) = std::env::var("KETO_WEBRTC_TURN_PROTOCOL")
            && !val.is_empty()
        {
            cfg.operator.webrtc.turn_protocol = val;
        }
        if let Ok(val) = std::env::var("KETO_WEBRTC_TURN_USERNAME")
            && !val.is_empty()
        {
            cfg.operator.webrtc.turn_username = Some(val);
        }
        if let Ok(val) = std::env::var("KETO_WEBRTC_TURN_SHARED_SECRET")
            && !val.is_empty()
        {
            cfg.operator.webrtc.turn_shared_secret = Some(val);
        }

        // Operator leader election overrides
        if let Ok(val) = std::env::var("KETO_OPERATOR_LEADER_ELECTION") {
            cfg.operator.leader_election.enabled = val == "true" || val == "1";
        }
        if let Ok(val) = std::env::var("KETO_OPERATOR_LEASE_NAME")
            && !val.is_empty()
        {
            cfg.operator.leader_election.lease_name = val;
        }

        cfg.server.auth = cfg.auth.clone();
        cfg.proxy.auth = cfg.auth.clone();

        Ok(cfg)
    }
}
