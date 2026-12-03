use keto_auth::AuthConfig;
use serde::{Deserialize, Serialize};

/// How `keto-server` constructs browser stream URLs for `keto-proxy`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum StreamRoutingMode {
    #[default]
    Subdomain,
    Path,
}

/// Configuration for the control-plane API server (`keto-server`).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ServerConfig {
    pub bind_addr: String,
    pub system_namespace: String,
    pub workspaces_namespace: String,
    pub public_base_url: String,
    pub proxy_public_base_url: String,
    pub stream_routing_mode: StreamRoutingMode,
    pub stream_base_domain: String,
    pub stream_scheme: String,
    pub cors_origins: Vec<String>,
    pub auth: AuthConfig,
}

impl Default for ServerConfig {
    fn default() -> Self {
        Self {
            bind_addr: "0.0.0.0:8080".to_string(),
            system_namespace: keto_crds::DEFAULT_SYSTEM_NAMESPACE.to_string(),
            workspaces_namespace: keto_crds::DEFAULT_WORKSPACES_NAMESPACE.to_string(),
            public_base_url: "http://localhost:8080".to_string(),
            proxy_public_base_url: "http://localhost:8081".to_string(),
            stream_routing_mode: StreamRoutingMode::Subdomain,
            stream_base_domain: "ws.keto.local".to_string(),
            stream_scheme: "https".to_string(),
            cors_origins: Vec::new(),
            auth: AuthConfig::default(),
        }
    }
}

impl ServerConfig {
    /// Builds the browser stream URL pointing to `keto-proxy` for a workspace or share grant.
    #[must_use]
    pub fn build_stream_url(
        &self,
        workspace_id: &str,
        share_id: Option<&str>,
        selkies_token: Option<&str>,
        viewer_shared_fragment: bool,
    ) -> String {
        let mut url = match self.stream_routing_mode {
            StreamRoutingMode::Subdomain => format!(
                "{}://{}.{}/",
                self.stream_scheme, workspace_id, self.stream_base_domain
            ),
            StreamRoutingMode::Path => format!(
                "{}/s/{}/",
                self.proxy_public_base_url.trim_end_matches('/'),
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

    /// Builds the shareable portal URL on `keto-web` (`<publicBaseUrl>/workspace/<id>?share=<share>`).
    #[must_use]
    pub fn build_portal_share_url(&self, workspace_id: &str, share_id: &str) -> String {
        format!(
            "{}/workspace/{}?share={}",
            self.public_base_url.trim_end_matches('/'),
            workspace_id,
            share_id
        )
    }
}
