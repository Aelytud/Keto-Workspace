use serde::{Deserialize, Serialize};

/// Authentication mode for `keto-server` and `keto-proxy`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum AuthMode {
    #[default]
    TrustedProxy,
    Oidc,
    Dev,
}

/// Complete authentication configuration.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AuthConfig {
    pub mode: AuthMode,
    pub admin_groups: Vec<String>,
    pub trusted_proxy: TrustedProxyConfig,
    pub oidc: OidcConfig,
    pub dev: DevAuthConfig,
    pub session_cookie_name: String,
    pub session_secret: Option<String>,
    pub session_ttl_secs: u64,
    pub cookie_secure: bool,
    pub cookie_domain: Option<String>,
}

impl Default for AuthConfig {
    fn default() -> Self {
        Self {
            mode: AuthMode::TrustedProxy,
            admin_groups: vec!["admins".to_string(), "keto-admins".to_string()],
            trusted_proxy: TrustedProxyConfig::default(),
            oidc: OidcConfig::default(),
            dev: DevAuthConfig::default(),
            session_cookie_name: "keto_session".to_string(),
            session_secret: None,
            session_ttl_secs: 28_800,
            cookie_secure: true,
            cookie_domain: None,
        }
    }
}

/// Configuration for Mode A: Authentik Proxy Outpost or compatible trusted auth proxy.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TrustedProxyConfig {
    /// CIDR blocks allowed to assert identity headers. Fail-closed when empty.
    pub trusted_cidrs: Vec<String>,
    /// Optional shared secret header checked with constant-time comparison.
    pub shared_secret_header: Option<String>,
    /// Expected shared secret value when `shared_secret_header` is set.
    pub shared_secret_value: Option<String>,
    pub username_header: String,
    pub uid_header: String,
    pub email_header: String,
    pub groups_header: String,
    pub groups_separator: String,
}

impl Default for TrustedProxyConfig {
    fn default() -> Self {
        Self {
            trusted_cidrs: Vec::new(),
            shared_secret_header: None,
            shared_secret_value: None,
            username_header: "X-authentik-username".to_string(),
            uid_header: "X-authentik-uid".to_string(),
            email_header: "X-authentik-email".to_string(),
            groups_header: "X-authentik-groups".to_string(),
            groups_separator: "|".to_string(),
        }
    }
}

/// Configuration for Mode B: Native OpenID Connect Authorization Code + PKCE.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct OidcConfig {
    pub issuer_url: String,
    pub client_id: String,
    pub client_secret: Option<String>,
    pub redirect_url: String,
    pub scopes: Vec<String>,
    pub groups_claim: String,
    pub post_login_redirect: String,
}

impl Default for OidcConfig {
    fn default() -> Self {
        Self {
            issuer_url: String::new(),
            client_id: String::new(),
            client_secret: None,
            redirect_url: String::new(),
            scopes: vec![
                "openid".to_string(),
                "profile".to_string(),
                "email".to_string(),
                "groups".to_string(),
            ],
            groups_claim: "groups".to_string(),
            post_login_redirect: "/".to_string(),
        }
    }
}

/// Static principal configuration for local `Dev` mode only.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DevAuthConfig {
    pub uid: String,
    pub username: String,
    pub email: Option<String>,
    pub groups: Vec<String>,
}

impl Default for DevAuthConfig {
    fn default() -> Self {
        Self {
            uid: "dev-uid-0001".to_string(),
            username: "dev".to_string(),
            email: Some("dev@keto.local".to_string()),
            groups: vec!["workspace-users".to_string(), "admins".to_string()],
        }
    }
}
