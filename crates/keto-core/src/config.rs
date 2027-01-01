//! `keto.yaml`: one file for all roles (`operator`, `server`, `proxy`, `all`).

use std::net::SocketAddr;

use kronos_auth::AuthConfig;
use kronos_config::Validator;
use kronos_http::ServerConfig;
use kronos_telemetry::TelemetryConfig;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use url::Url;

use crate::{DEFAULT_SYSTEM_NAMESPACE, DEFAULT_WORKSPACES_NAMESPACE};

/// Root configuration. See `docs/configuration.md`.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    /// Control-plane API (`keto server`) and the admin port of every role.
    pub server: ServerConfig,
    /// Shared by the API and the stream proxy. Set `session.cookie_domain` to the parent domain
    /// when streams run on `*.<streams.base_domain>` so the session reaches the proxy.
    pub auth: AuthConfig,
    #[serde(default = "crate::rbac::default_rbac_config")]
    pub rbac: kronos_rbac::RbacConfig,
    pub telemetry: TelemetryConfig,
    pub kubernetes: KubernetesConfig,
    pub streams: StreamsConfig,
    pub operator: OperatorConfig,
    pub proxy: ProxyConfig,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            server: ServerConfig::default(),
            auth: AuthConfig::default(),
            rbac: crate::rbac::default_rbac_config(),
            telemetry: TelemetryConfig::default(),
            kubernetes: KubernetesConfig::default(),
            streams: StreamsConfig::default(),
            operator: OperatorConfig::default(),
            proxy: ProxyConfig::default(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct KubernetesConfig {
    /// Namespace of templates, workspaces, quotas and policies (CRs).
    pub system_namespace: String,
    /// Namespace of the workspace pods, PVCs and secrets.
    pub workspaces_namespace: String,
}

impl Default for KubernetesConfig {
    fn default() -> Self {
        Self {
            system_namespace: DEFAULT_SYSTEM_NAMESPACE.to_string(),
            workspaces_namespace: DEFAULT_WORKSPACES_NAMESPACE.to_string(),
        }
    }
}

/// How stream URLs handed to users look.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum StreamRoutingMode {
    /// `<scheme>://<workspace>.<base_domain>/`
    #[default]
    Subdomain,
    /// `<proxy_public_url>/s/<workspace>/`
    Path,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct StreamsConfig {
    pub routing_mode: StreamRoutingMode,
    pub base_domain: String,
    pub scheme: String,
    /// Public URL of the stream proxy (path routing).
    pub proxy_public_url: Option<Url>,
}

impl Default for StreamsConfig {
    fn default() -> Self {
        Self {
            routing_mode: StreamRoutingMode::Subdomain,
            base_domain: "ws.keto.local".to_string(),
            scheme: "https".to_string(),
            proxy_public_url: None,
        }
    }
}

impl StreamsConfig {
    /// Stream URL for a workspace, optionally with a share id and a Selkies token fragment.
    #[must_use]
    pub fn stream_url(
        &self,
        workspace_id: &str,
        share_id: Option<&str>,
        selkies_token: Option<&str>,
        viewer_shared_fragment: bool,
    ) -> String {
        let mut url = match self.routing_mode {
            StreamRoutingMode::Subdomain => {
                format!("{}://{}.{}/", self.scheme, workspace_id, self.base_domain)
            }
            StreamRoutingMode::Path => format!(
                "{}/s/{}/",
                self.proxy_public_url
                    .as_ref()
                    .map_or("", |u| u.as_str())
                    .trim_end_matches('/'),
                workspace_id
            ),
        };
        if let Some(share) = share_id {
            url.push_str("?share=");
            url.push_str(share);
        }
        if let Some(tok) = selkies_token {
            url.push_str("#token=");
            url.push_str(tok);
        } else if viewer_shared_fragment {
            url.push_str("#shared");
        }
        url
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct OperatorConfig {
    pub reconcile_interval_secs: u64,
    /// Pre-pull template images on all nodes via a `DaemonSet`.
    pub prepull_enabled: bool,
    pub prepull_pause_image: String,
    pub webrtc: WebRtcConfig,
    pub leader_election: LeaderElectionConfig,
}

impl Default for OperatorConfig {
    fn default() -> Self {
        Self {
            reconcile_interval_secs: 30,
            prepull_enabled: true,
            prepull_pause_image: "registry.k8s.io/pause:3.10".to_string(),
            webrtc: WebRtcConfig::default(),
            leader_election: LeaderElectionConfig::default(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct WebRtcConfig {
    pub enabled: bool,
    pub turn_server: Option<String>,
    pub turn_port: u16,
    pub turn_protocol: String,
    pub turn_username: Option<String>,
    /// `KETO_OPERATOR__WEBRTC__TURN_SHARED_SECRET`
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

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct LeaderElectionConfig {
    pub enabled: bool,
    pub lease_name: String,
    /// Defaults to the pod name (`HOSTNAME`).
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

/// Which request shapes the stream proxy accepts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ProxyRoutingMode {
    #[default]
    Both,
    Subdomain,
    Path,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct ProxyConfig {
    /// Stream proxy listener (`keto proxy`); its admin endpoints use `server.admin_bind`.
    pub bind: SocketAddr,
    pub routing_mode: ProxyRoutingMode,
    pub activity_flush_interval_secs: u64,
}

impl Default for ProxyConfig {
    fn default() -> Self {
        Self {
            bind: SocketAddr::from(([0, 0, 0, 0], 8081)),
            routing_mode: ProxyRoutingMode::Both,
            activity_flush_interval_secs: 5,
        }
    }
}

impl Config {
    /// Portal URL that opens a shared workspace.
    #[must_use]
    pub fn portal_share_url(&self, workspace_id: &str, share_id: &str) -> String {
        format!(
            "{}/workspace/{workspace_id}?share={share_id}",
            self.server
                .public_url
                .as_ref()
                .map_or("", |u| u.as_str())
                .trim_end_matches('/'),
        )
    }
}

impl Config {
    /// Portal URL that lets a guest in.
    #[must_use]
    pub fn portal_invite_url(&self, invite: &str) -> String {
        format!(
            "{}/invite/{invite}",
            self.server
                .public_url
                .as_ref()
                .map_or("", |u| u.as_str())
                .trim_end_matches('/'),
        )
    }
}

impl kronos_config::AppConfig for Config {
    const APP: &'static str = "keto";

    fn validate(&self, v: &mut Validator) {
        v.section("server", |v| self.server.validate(v));
        v.section("auth", |v| {
            self.auth.validate(v, self.server.public_url.is_some());
        });
        v.section("kubernetes", |v| {
            for (field, ns) in [
                ("system_namespace", &self.kubernetes.system_namespace),
                (
                    "workspaces_namespace",
                    &self.kubernetes.workspaces_namespace,
                ),
            ] {
                v.check(
                    crate::is_valid_dns_label(ns),
                    field,
                    format!("'{ns}' is not a valid namespace name"),
                );
            }
        });
        v.section("streams", |v| {
            let s = &self.streams;
            v.check(
                matches!(s.scheme.as_str(), "http" | "https"),
                "scheme",
                "must be http or https",
            );
            match s.routing_mode {
                StreamRoutingMode::Subdomain => {
                    v.check(!s.base_domain.trim().is_empty(), "base_domain", "required for subdomain routing");
                }
                StreamRoutingMode::Path => {
                    v.check(s.proxy_public_url.is_some(), "proxy_public_url", "required for path routing");
                }
            }
            if s.routing_mode == StreamRoutingMode::Subdomain
                && (self.auth.oidc.enabled || self.auth.local.enabled)
            {
                v.check(
                    self.auth.session.cookie_domain.is_some(),
                    "routing_mode",
                    "subdomain streams need auth.session.cookie_domain (parent domain) so the session reaches the proxy",
                );
            }
        });
        v.section("operator", |v| {
            let o = &self.operator;
            v.check(
                o.reconcile_interval_secs > 0,
                "reconcile_interval_secs",
                "must be > 0",
            );
            if o.webrtc.enabled {
                v.check(
                    o.webrtc.turn_server.is_some(),
                    "webrtc.turn_server",
                    "required when webrtc is enabled",
                );
            }
            if o.leader_election.enabled {
                let le = &o.leader_election;
                v.check(
                    le.lease_duration_secs > 0,
                    "leader_election.lease_duration_secs",
                    "must be > 0",
                );
                v.check(
                    le.renew_interval_secs > 0
                        && i64::try_from(le.renew_interval_secs).unwrap_or(i64::MAX)
                            < i64::from(le.lease_duration_secs),
                    "leader_election.renew_interval_secs",
                    "must be > 0 and shorter than lease_duration_secs",
                );
            }
        });
        v.section("proxy", |v| {
            v.check(
                self.proxy.bind != self.server.bind && self.proxy.bind != self.server.admin_bind,
                "bind",
                "must differ from server.bind and server.admin_bind",
            );
            v.check(
                self.proxy.activity_flush_interval_secs > 0,
                "activity_flush_interval_secs",
                "must be > 0",
            );
        });
    }
}
