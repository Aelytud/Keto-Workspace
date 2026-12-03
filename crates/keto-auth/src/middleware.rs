use std::net::{IpAddr, SocketAddr};

use axum::Router;
use axum::extract::{ConnectInfo, FromRef, FromRequestParts};
use axum::http::HeaderMap;
use axum::http::request::Parts;
use axum_extra::extract::CookieJar;

use crate::config::{AuthConfig, AuthMode};
use crate::oidc::OidcAuthenticator;
use crate::principal::{AuthError, Principal};
use crate::session::SessionCipher;
use crate::trusted_proxy::TrustedProxyAuthenticator;

/// Unified authenticator supporting Trusted Proxy (Authentik Outpost), native OIDC, and Dev mode.
#[derive(Clone)]
pub struct Authenticator {
    mode: AuthMode,
    admin_groups: Vec<String>,
    session_cookie_name: String,
    trusted_proxy: Option<TrustedProxyAuthenticator>,
    oidc: Option<OidcAuthenticator>,
    dev_principal: Option<Principal>,
}

impl Authenticator {
    /// Constructs an [`Authenticator`] from configuration, failing closed on invalid auth settings.
    pub fn from_config(config: &AuthConfig) -> Result<Self, AuthError> {
        match config.mode {
            AuthMode::TrustedProxy => {
                let trusted_proxy = TrustedProxyAuthenticator::new(config.trusted_proxy.clone())?;
                Ok(Self {
                    mode: AuthMode::TrustedProxy,
                    admin_groups: config.admin_groups.clone(),
                    session_cookie_name: config.session_cookie_name.clone(),
                    trusted_proxy: Some(trusted_proxy),
                    oidc: None,
                    dev_principal: None,
                })
            }
            AuthMode::Oidc => {
                let secret = config.session_secret.as_deref().ok_or_else(|| {
                    AuthError::InvalidConfiguration(
                        "auth.sessionSecret is required when auth.mode is 'oidc'".to_string(),
                    )
                })?;
                let cipher = SessionCipher::from_secret(secret)?;
                let oidc = OidcAuthenticator::new(
                    config.oidc.clone(),
                    config.admin_groups.clone(),
                    cipher,
                    config.session_cookie_name.clone(),
                    config.session_ttl_secs,
                    config.cookie_secure,
                    config.cookie_domain.clone(),
                )?;
                Ok(Self {
                    mode: AuthMode::Oidc,
                    admin_groups: config.admin_groups.clone(),
                    session_cookie_name: config.session_cookie_name.clone(),
                    trusted_proxy: None,
                    oidc: Some(oidc),
                    dev_principal: None,
                })
            }
            AuthMode::Dev => {
                let is_admin = config
                    .dev
                    .groups
                    .iter()
                    .any(|g| config.admin_groups.iter().any(|ag| ag == g));
                let principal = Principal {
                    uid: config.dev.uid.clone(),
                    username: config.dev.username.clone(),
                    email: config.dev.email.clone(),
                    groups: config.dev.groups.clone(),
                    is_admin,
                };
                Ok(Self {
                    mode: AuthMode::Dev,
                    admin_groups: config.admin_groups.clone(),
                    session_cookie_name: config.session_cookie_name.clone(),
                    trusted_proxy: None,
                    oidc: None,
                    dev_principal: Some(principal),
                })
            }
        }
    }

    /// Returns the configured authentication mode.
    #[must_use]
    pub fn mode(&self) -> AuthMode {
        self.mode
    }

    /// Returns the session cookie name so proxies can strip inbound auth cookies before upstream forwarding.
    #[must_use]
    pub fn session_cookie_name(&self) -> &str {
        &self.session_cookie_name
    }

    /// Returns optional OIDC routes (`/auth/login`, `/auth/callback`, `/auth/logout`) when OIDC mode is active.
    #[must_use]
    pub fn oidc_router(&self) -> Option<Router> {
        self.oidc.as_ref().map(OidcAuthenticator::router)
    }

    /// Authenticates an incoming HTTP or WebSocket upgrade request.
    pub fn authenticate_headers(
        &self,
        peer_ip: Option<IpAddr>,
        headers: &HeaderMap,
    ) -> Result<Principal, AuthError> {
        match self.mode {
            AuthMode::TrustedProxy => {
                let tp = self.trusted_proxy.as_ref().ok_or_else(|| {
                    AuthError::InvalidConfiguration("trusted proxy authenticator missing".into())
                })?;
                tp.authenticate(peer_ip, headers, &self.admin_groups)
            }
            AuthMode::Oidc => {
                let oidc = self.oidc.as_ref().ok_or_else(|| {
                    AuthError::InvalidConfiguration("oidc authenticator missing".into())
                })?;
                let jar = CookieJar::from_headers(headers);
                let cookie = jar.get(&self.session_cookie_name).ok_or_else(|| {
                    AuthError::Unauthenticated("missing session cookie".to_string())
                })?;
                oidc.authenticate_session_cookie(cookie.value())
            }
            AuthMode::Dev => self.dev_principal.clone().ok_or_else(|| {
                AuthError::InvalidConfiguration("dev principal missing".to_string())
            }),
        }
    }
}

/// Axum extractor that requires an authenticated [`Principal`].
#[derive(Debug, Clone)]
pub struct AuthPrincipal(pub Principal);

impl<S> FromRequestParts<S> for AuthPrincipal
where
    S: Send + Sync,
    Authenticator: FromRef<S>,
{
    type Rejection = AuthError;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        let auth = Authenticator::from_ref(state);
        let peer_ip = parts
            .extensions
            .get::<ConnectInfo<SocketAddr>>()
            .map(|ci| ci.0.ip());
        let principal = auth.authenticate_headers(peer_ip, &parts.headers)?;
        Ok(Self(principal))
    }
}

/// Axum extractor that yields `Some(Principal)` when authenticated or `None` when unauthenticated.
#[derive(Debug, Clone)]
pub struct OptionalAuthPrincipal(pub Option<Principal>);

impl<S> FromRequestParts<S> for OptionalAuthPrincipal
where
    S: Send + Sync,
    Authenticator: FromRef<S>,
{
    type Rejection = AuthError;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        let auth = Authenticator::from_ref(state);
        let peer_ip = parts
            .extensions
            .get::<ConnectInfo<SocketAddr>>()
            .map(|ci| ci.0.ip());
        match auth.authenticate_headers(peer_ip, &parts.headers) {
            Ok(principal) => Ok(Self(Some(principal))),
            Err(AuthError::Unauthenticated(_)) => Ok(Self(None)),
            Err(err) => Err(err),
        }
    }
}
