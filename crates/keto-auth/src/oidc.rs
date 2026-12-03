use std::collections::BTreeMap;
use std::sync::Arc;

use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use axum_extra::extract::CookieJar;
use axum_extra::extract::cookie::{Cookie, SameSite};
use chrono::Utc;
use openidconnect::core::{
    CoreAuthDisplay, CoreAuthPrompt, CoreAuthenticationFlow, CoreErrorResponseType,
    CoreGenderClaim, CoreJsonWebKey, CoreJweContentEncryptionAlgorithm, CoreJwsSigningAlgorithm,
    CoreProviderMetadata, CoreRevocableToken, CoreRevocationErrorResponse,
    CoreTokenIntrospectionResponse, CoreTokenType,
};
use openidconnect::{
    AdditionalClaims, AuthorizationCode, Client, ClientId, ClientSecret, CsrfToken,
    EmptyExtraTokenFields, EndpointMaybeSet, EndpointNotSet, EndpointSet, IdTokenClaims,
    IdTokenFields, IssuerUrl, Nonce, OAuth2TokenResponse, PkceCodeChallenge, PkceCodeVerifier,
    RedirectUrl, Scope, StandardErrorResponse, StandardTokenResponse, TokenResponse,
    UserInfoClaims,
};
use serde::{Deserialize, Serialize};
use subtle::ConstantTimeEq;
use tokio::sync::OnceCell;
use tracing::warn;

use crate::config::OidcConfig;
use crate::principal::{AuthError, Principal};
use crate::session::{OidcTransaction, SessionCipher};

const OIDC_TX_COOKIE: &str = "keto_oidc_tx";
const OIDC_TX_TTL_SECS: i64 = 600;

/// Captures arbitrary OIDC JSON claims (such as `groups`) alongside standard OIDC claims.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct DynamicAdditionalClaims(pub BTreeMap<String, serde_json::Value>);

impl AdditionalClaims for DynamicAdditionalClaims {}

pub type KetoIdTokenFields = IdTokenFields<
    DynamicAdditionalClaims,
    EmptyExtraTokenFields,
    CoreGenderClaim,
    CoreJweContentEncryptionAlgorithm,
    CoreJwsSigningAlgorithm,
>;

pub type KetoTokenResponse = StandardTokenResponse<KetoIdTokenFields, CoreTokenType>;

pub type KetoOidcClient = Client<
    DynamicAdditionalClaims,
    CoreAuthDisplay,
    CoreGenderClaim,
    CoreJweContentEncryptionAlgorithm,
    CoreJsonWebKey,
    CoreAuthPrompt,
    StandardErrorResponse<CoreErrorResponseType>,
    KetoTokenResponse,
    CoreTokenIntrospectionResponse,
    CoreRevocableToken,
    CoreRevocationErrorResponse,
    EndpointSet,
    EndpointNotSet,
    EndpointNotSet,
    EndpointNotSet,
    EndpointMaybeSet,
    EndpointMaybeSet,
>;

/// Native OpenID Connect Authorization Code + PKCE authenticator.
#[derive(Clone)]
pub struct OidcAuthenticator {
    inner: Arc<OidcInner>,
}

struct OidcInner {
    config: OidcConfig,
    admin_groups: Vec<String>,
    cipher: SessionCipher,
    session_cookie_name: String,
    session_ttl_secs: u64,
    cookie_secure: bool,
    cookie_domain: Option<String>,
    http_client: openidconnect::reqwest::Client,
    client: OnceCell<KetoOidcClient>,
}

impl OidcAuthenticator {
    /// Validates OIDC configuration and prepares a lazily-discovering OIDC client.
    pub fn new(
        config: OidcConfig,
        admin_groups: Vec<String>,
        cipher: SessionCipher,
        session_cookie_name: String,
        session_ttl_secs: u64,
        cookie_secure: bool,
        cookie_domain: Option<String>,
    ) -> Result<Self, AuthError> {
        if config.issuer_url.trim().is_empty() {
            return Err(AuthError::InvalidConfiguration(
                "oidc.issuerUrl must not be empty".to_string(),
            ));
        }
        if config.client_id.trim().is_empty() {
            return Err(AuthError::InvalidConfiguration(
                "oidc.clientId must not be empty".to_string(),
            ));
        }
        if config.redirect_url.trim().is_empty() {
            return Err(AuthError::InvalidConfiguration(
                "oidc.redirectUrl must not be empty".to_string(),
            ));
        }

        // Validate URLs eagerly so misconfiguration fails on startup.
        IssuerUrl::new(config.issuer_url.clone())
            .map_err(|e| AuthError::InvalidConfiguration(format!("invalid oidc.issuerUrl: {e}")))?;
        RedirectUrl::new(config.redirect_url.clone()).map_err(|e| {
            AuthError::InvalidConfiguration(format!("invalid oidc.redirectUrl: {e}"))
        })?;

        let http_client = openidconnect::reqwest::ClientBuilder::new()
            .redirect(openidconnect::reqwest::redirect::Policy::none())
            .build()
            .map_err(|e| AuthError::Oidc(format!("failed to build OIDC HTTP client: {e}")))?;

        Ok(Self {
            inner: Arc::new(OidcInner {
                config,
                admin_groups,
                cipher,
                session_cookie_name,
                session_ttl_secs,
                cookie_secure,
                cookie_domain,
                http_client,
                client: OnceCell::new(),
            }),
        })
    }

    async fn client(&self) -> Result<&KetoOidcClient, AuthError> {
        self.inner
            .client
            .get_or_try_init(|| async {
                let issuer = IssuerUrl::new(self.inner.config.issuer_url.clone()).map_err(|e| {
                    AuthError::InvalidConfiguration(format!("invalid issuerUrl: {e}"))
                })?;
                let metadata =
                    CoreProviderMetadata::discover_async(issuer, &self.inner.http_client)
                        .await
                        .map_err(|e| AuthError::Oidc(format!("OIDC discovery failed: {e}")))?;

                let redirect =
                    RedirectUrl::new(self.inner.config.redirect_url.clone()).map_err(|e| {
                        AuthError::InvalidConfiguration(format!("invalid redirectUrl: {e}"))
                    })?;

                let client = KetoOidcClient::from_provider_metadata(
                    metadata,
                    ClientId::new(self.inner.config.client_id.clone()),
                    self.inner
                        .config
                        .client_secret
                        .as_ref()
                        .filter(|s| !s.is_empty())
                        .cloned()
                        .map(ClientSecret::new),
                )
                .set_redirect_uri(redirect);

                Ok(client)
            })
            .await
    }

    /// Decrypts and validates a session cookie token into a [`Principal`].
    pub fn authenticate_session_cookie(&self, cookie_val: &str) -> Result<Principal, AuthError> {
        self.inner.cipher.open_session(cookie_val)
    }

    /// Returns the Axum router providing `/auth/login`, `/auth/callback`, and `/auth/logout`.
    pub fn router(&self) -> Router {
        Router::new()
            .route("/auth/login", get(login_handler))
            .route("/auth/callback", get(callback_handler))
            .route("/auth/logout", post(logout_handler))
            .with_state(self.clone())
    }
}

#[derive(Deserialize)]
struct LoginQuery {
    return_to: Option<String>,
}

#[derive(Deserialize)]
struct CallbackQuery {
    code: Option<String>,
    state: Option<String>,
    error: Option<String>,
    error_description: Option<String>,
}

async fn login_handler(
    State(auth): State<OidcAuthenticator>,
    jar: CookieJar,
    Query(query): Query<LoginQuery>,
) -> Result<(CookieJar, Response), AuthError> {
    let client = auth.client().await?;
    let (pkce_challenge, pkce_verifier) = PkceCodeChallenge::new_random_sha256();

    let mut req = client.authorize_url(
        CoreAuthenticationFlow::AuthorizationCode,
        CsrfToken::new_random,
        Nonce::new_random,
    );
    for scope in &auth.inner.config.scopes {
        if scope != "openid" {
            req = req.add_scope(Scope::new(scope.clone()));
        }
    }
    let (auth_url, csrf_token, nonce) = req.set_pkce_challenge(pkce_challenge).url();

    let return_to = sanitize_return_to(
        query.return_to.as_deref(),
        &auth.inner.config.post_login_redirect,
    );
    let tx = OidcTransaction {
        state: csrf_token.secret().clone(),
        nonce: nonce.secret().clone(),
        pkce_verifier: pkce_verifier.secret().clone(),
        return_to,
        expires_at: Utc::now().timestamp() + OIDC_TX_TTL_SECS,
    };
    let sealed_tx = auth.inner.cipher.seal_json(&tx)?;

    let mut tx_cookie = Cookie::new(OIDC_TX_COOKIE, sealed_tx);
    tx_cookie.set_http_only(true);
    tx_cookie.set_secure(auth.inner.cookie_secure);
    tx_cookie.set_same_site(SameSite::Lax);
    tx_cookie.set_path("/auth");

    Ok((
        jar.add(tx_cookie),
        Redirect::temporary(auth_url.as_str()).into_response(),
    ))
}

async fn callback_handler(
    State(auth): State<OidcAuthenticator>,
    jar: CookieJar,
    Query(query): Query<CallbackQuery>,
) -> Result<(CookieJar, Response), AuthError> {
    if let Some(err) = query.error {
        let desc = query.error_description.unwrap_or_default();
        return Err(AuthError::Unauthenticated(format!(
            "OIDC provider returned error '{err}': {desc}"
        )));
    }

    let code = query
        .code
        .filter(|s| !s.is_empty())
        .ok_or_else(|| AuthError::Unauthenticated("missing OIDC authorization code".to_string()))?;
    let state = query
        .state
        .filter(|s| !s.is_empty())
        .ok_or_else(|| AuthError::Unauthenticated("missing OIDC state".to_string()))?;

    let tx_cookie = jar
        .get(OIDC_TX_COOKIE)
        .ok_or_else(|| AuthError::Unauthenticated("missing OIDC transaction cookie".to_string()))?;
    let tx: OidcTransaction = auth.inner.cipher.open_json(tx_cookie.value())?;
    if tx.expires_at <= Utc::now().timestamp() {
        return Err(AuthError::Unauthenticated(
            "OIDC login transaction expired".to_string(),
        ));
    }
    let state_ok: bool = state.as_bytes().ct_eq(tx.state.as_bytes()).into();
    if !state_ok {
        return Err(AuthError::Unauthenticated(
            "OIDC state mismatch".to_string(),
        ));
    }

    let client = auth.client().await?;
    let token_request = client
        .exchange_code(AuthorizationCode::new(code))
        .map_err(|e| AuthError::Oidc(format!("OIDC token endpoint unavailable: {e}")))?;

    let token_response = token_request
        .set_pkce_verifier(PkceCodeVerifier::new(tx.pkce_verifier))
        .request_async(&auth.inner.http_client)
        .await
        .map_err(|e| AuthError::Oidc(format!("OIDC code exchange failed: {e}")))?;

    let id_token = token_response
        .id_token()
        .ok_or_else(|| AuthError::Oidc("OIDC response did not include an id_token".to_string()))?;

    let expected_nonce = Nonce::new(tx.nonce);
    let claims = id_token
        .claims(&client.id_token_verifier(), &expected_nonce)
        .map_err(|e| AuthError::Unauthenticated(format!("ID token verification failed: {e}")))?;

    let mut extra_claims = &claims.additional_claims().0;
    let mut user_info_claims: Option<UserInfoClaims<DynamicAdditionalClaims, CoreGenderClaim>> =
        None;
    if !extra_claims.contains_key(&auth.inner.config.groups_claim)
        && client.user_info_url().is_some()
        && let Ok(req) = client.user_info(
            token_response.access_token().clone(),
            Some(claims.subject().clone()),
        )
    {
        match req.request_async(&auth.inner.http_client).await {
            Ok(info) => {
                user_info_claims = Some(info);
            }
            Err(err) => {
                warn!(error = %err, "OIDC userinfo lookup failed; continuing with ID token claims");
            }
        }
    }
    if let Some(ref info) = user_info_claims {
        extra_claims = &info.additional_claims().0;
    }

    let principal = principal_from_oidc_claims(
        claims,
        extra_claims,
        &auth.inner.config.groups_claim,
        &auth.inner.admin_groups,
    );

    let sealed_session = auth
        .inner
        .cipher
        .seal_session(&principal, auth.inner.session_ttl_secs)?;

    let mut session_cookie = Cookie::new(auth.inner.session_cookie_name.clone(), sealed_session);
    session_cookie.set_http_only(true);
    session_cookie.set_secure(auth.inner.cookie_secure);
    session_cookie.set_same_site(SameSite::Lax);
    session_cookie.set_path("/");
    if let Some(ref domain) = auth.inner.cookie_domain
        && !domain.is_empty()
    {
        session_cookie.set_domain(domain.clone());
    }

    let mut clear_tx = Cookie::new(OIDC_TX_COOKIE, "");
    clear_tx.set_path("/auth");
    clear_tx.make_removal();

    let jar = jar.remove(clear_tx).add(session_cookie);
    Ok((jar, Redirect::temporary(&tx.return_to).into_response()))
}

async fn logout_handler(State(auth): State<OidcAuthenticator>, jar: CookieJar) -> Response {
    let mut clear = Cookie::new(auth.inner.session_cookie_name.clone(), "");
    clear.set_path("/");
    clear.set_http_only(true);
    clear.set_secure(auth.inner.cookie_secure);
    clear.set_same_site(SameSite::Lax);
    clear.make_removal();
    if let Some(ref domain) = auth.inner.cookie_domain
        && !domain.is_empty()
    {
        clear.set_domain(domain.clone());
    }

    (
        jar.add(clear),
        (
            StatusCode::OK,
            Json(serde_json::json!({ "loggedOut": true })),
        ),
    )
        .into_response()
}

/// Extracts a [`Principal`] from verified OIDC ID token claims and optional supplemental claims.
#[must_use]
pub fn principal_from_oidc_claims(
    id_claims: &IdTokenClaims<DynamicAdditionalClaims, CoreGenderClaim>,
    group_source_claims: &BTreeMap<String, serde_json::Value>,
    groups_claim_name: &str,
    admin_groups: &[String],
) -> Principal {
    let uid = id_claims.subject().as_str().to_string();
    let email = id_claims.email().map(|e| e.as_str().to_string());
    let username = id_claims
        .preferred_username()
        .map(|u| u.as_str().to_string())
        .or_else(|| email.clone())
        .unwrap_or_else(|| uid.clone());

    let mut groups = extract_groups(group_source_claims, groups_claim_name);
    if groups.is_empty() {
        groups = extract_groups(&id_claims.additional_claims().0, groups_claim_name);
    }

    let is_admin = groups.iter().any(|g| admin_groups.iter().any(|ag| ag == g));

    Principal {
        uid,
        username,
        email,
        groups,
        is_admin,
    }
}

/// Extracts string group names from a JSON claims map (supporting array of strings or delimited string).
#[must_use]
pub fn extract_groups(
    claims: &BTreeMap<String, serde_json::Value>,
    claim_name: &str,
) -> Vec<String> {
    match claims.get(claim_name) {
        Some(serde_json::Value::Array(items)) => items
            .iter()
            .filter_map(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string)
            .collect(),
        Some(serde_json::Value::String(raw)) => raw
            .split(['|', ','])
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string)
            .collect(),
        _ => Vec::new(),
    }
}

/// Ensures `return_to` stays on the local origin to prevent open redirects.
#[must_use]
pub fn sanitize_return_to(raw: Option<&str>, fallback: &str) -> String {
    match raw.map(str::trim) {
        Some(path)
            if path.starts_with('/')
                && !path.starts_with("//")
                && !path.contains('\r')
                && !path.contains('\n') =>
        {
            path.to_string()
        }
        _ => fallback.to_string(),
    }
}
