pub mod config;
pub mod middleware;
pub mod oidc;
pub mod principal;
pub mod session;
pub mod trusted_proxy;

pub use config::{AuthConfig, AuthMode, DevAuthConfig, OidcConfig, TrustedProxyConfig};
pub use middleware::{AuthPrincipal, Authenticator, OptionalAuthPrincipal};
pub use oidc::{
    DynamicAdditionalClaims, OidcAuthenticator, extract_groups, principal_from_oidc_claims,
    sanitize_return_to,
};
pub use principal::{AuthError, Principal};
pub use session::{OidcTransaction, SessionCipher, SessionPayload};
pub use trusted_proxy::TrustedProxyAuthenticator;

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::net::{IpAddr, Ipv4Addr, SocketAddr};

    use axum::Router;
    use axum::body::Body;
    use axum::extract::ConnectInfo;
    use axum::http::{Request, StatusCode};
    use axum::routing::get;
    use chrono::Utc;
    use tower::ServiceExt;

    use super::*;

    fn trusted_proxy_config() -> AuthConfig {
        AuthConfig {
            mode: AuthMode::TrustedProxy,
            admin_groups: vec!["admins".to_string()],
            trusted_proxy: TrustedProxyConfig {
                trusted_cidrs: vec!["10.42.0.0/16".to_string()],
                shared_secret_header: Some("X-Keto-Proxy-Secret".to_string()),
                shared_secret_value: Some("super-secret-value".to_string()),
                ..TrustedProxyConfig::default()
            },
            ..AuthConfig::default()
        }
    }

    #[test]
    fn trusted_proxy_accepts_valid_headers_and_computes_admin() {
        let auth = Authenticator::from_config(&trusted_proxy_config()).unwrap();
        let mut headers = axum::http::HeaderMap::new();
        headers.insert("X-Keto-Proxy-Secret", "super-secret-value".parse().unwrap());
        headers.insert("X-authentik-username", "alice".parse().unwrap());
        headers.insert("X-authentik-uid", "uid-1".parse().unwrap());
        headers.insert("X-authentik-email", "alice@example.org".parse().unwrap());
        headers.insert(
            "X-authentik-groups",
            "workspace-users|admins".parse().unwrap(),
        );

        let ip = Some(IpAddr::V4(Ipv4Addr::new(10, 42, 1, 5)));
        let principal = auth.authenticate_headers(ip, &headers).unwrap();
        assert_eq!(principal.username, "alice");
        assert_eq!(principal.uid, "uid-1");
        assert_eq!(principal.email.as_deref(), Some("alice@example.org"));
        assert_eq!(principal.groups, vec!["workspace-users", "admins"]);
        assert!(principal.is_admin);
    }

    #[test]
    fn trusted_proxy_rejects_untrusted_ip_missing_ip_and_bad_secret() {
        let auth = Authenticator::from_config(&trusted_proxy_config()).unwrap();
        let mut headers = axum::http::HeaderMap::new();
        headers.insert("X-Keto-Proxy-Secret", "super-secret-value".parse().unwrap());
        headers.insert("X-authentik-username", "alice".parse().unwrap());

        // Missing ConnectInfo peer IP fails closed
        assert!(matches!(
            auth.authenticate_headers(None, &headers),
            Err(AuthError::Unauthenticated(_))
        ));

        // Untrusted source CIDR rejected
        let untrusted = Some(IpAddr::V4(Ipv4Addr::new(192, 168, 1, 10)));
        assert!(matches!(
            auth.authenticate_headers(untrusted, &headers),
            Err(AuthError::Unauthenticated(_))
        ));

        // Empty trusted_cidrs fails closed
        let mut empty_cfg = trusted_proxy_config();
        empty_cfg.trusted_proxy.trusted_cidrs.clear();
        let empty_auth = Authenticator::from_config(&empty_cfg).unwrap();
        let trusted = Some(IpAddr::V4(Ipv4Addr::new(10, 42, 1, 5)));
        assert!(matches!(
            empty_auth.authenticate_headers(trusted, &headers),
            Err(AuthError::Unauthenticated(_))
        ));

        // Wrong shared secret rejected
        headers.insert("X-Keto-Proxy-Secret", "wrong-secret".parse().unwrap());
        assert!(matches!(
            auth.authenticate_headers(trusted, &headers),
            Err(AuthError::Unauthenticated(_))
        ));
    }

    #[test]
    fn session_cipher_roundtrip_tamper_and_expiry() {
        let cipher = SessionCipher::from_secret("my-secret-passphrase").unwrap();
        let principal = Principal {
            uid: "u-42".to_string(),
            username: "bob".to_string(),
            email: None,
            groups: vec!["workspace-users".to_string()],
            is_admin: false,
        };

        let token = cipher.seal_session(&principal, 3600).unwrap();
        let opened = cipher.open_session(&token).unwrap();
        assert_eq!(opened, principal);

        // Tamper token
        let mut chars: Vec<char> = token.chars().collect();
        let last = chars.len() - 1;
        chars[last] = if chars[last] == 'A' { 'B' } else { 'A' };
        let tampered: String = chars.into_iter().collect();
        assert!(cipher.open_session(&tampered).is_err());

        // Expired token
        let expired = cipher
            .seal_json(&SessionPayload {
                principal,
                expires_at: Utc::now().timestamp() - 10,
            })
            .unwrap();
        assert!(matches!(
            cipher.open_session(&expired),
            Err(AuthError::Unauthenticated(_))
        ));
    }

    #[test]
    fn oidc_claims_and_return_to_sanitization() {
        let mut map = BTreeMap::new();
        map.insert(
            "groups".to_string(),
            serde_json::json!(["devs", "keto-admins"]),
        );
        assert_eq!(extract_groups(&map, "groups"), vec!["devs", "keto-admins"]);

        assert_eq!(sanitize_return_to(Some("/workspaces"), "/"), "/workspaces");
        assert_eq!(sanitize_return_to(Some("https://evil.com"), "/"), "/");
        assert_eq!(sanitize_return_to(Some("//evil.com/path"), "/"), "/");
    }

    #[tokio::test]
    async fn axum_extractor_enforces_trusted_proxy_and_oidc_cookie() {
        let tp_auth = Authenticator::from_config(&trusted_proxy_config()).unwrap();
        let app = Router::new()
            .route(
                "/whoami",
                get(|AuthPrincipal(p): AuthPrincipal| async move { p.username }),
            )
            .with_state(tp_auth);

        let mut req = Request::builder()
            .uri("/whoami")
            .header("X-Keto-Proxy-Secret", "super-secret-value")
            .header("X-authentik-username", "alice")
            .body(Body::empty())
            .unwrap();
        req.extensions_mut()
            .insert(ConnectInfo(SocketAddr::from(([10, 42, 0, 5], 12345))));

        let resp = app.clone().oneshot(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK);

        // Missing ConnectInfo fails with 401
        let unauth_req = Request::builder()
            .uri("/whoami")
            .header("X-Keto-Proxy-Secret", "super-secret-value")
            .header("X-authentik-username", "alice")
            .body(Body::empty())
            .unwrap();
        let resp = app.oneshot(unauth_req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);

        // Native OIDC cookie verification via Axum extractor
        let oidc_cfg = AuthConfig {
            mode: AuthMode::Oidc,
            session_secret: Some("oidc-cookie-secret".to_string()),
            oidc: OidcConfig {
                issuer_url: "https://idp.example.com/application/o/keto/".to_string(),
                client_id: "keto".to_string(),
                redirect_url: "https://keto.example.com/auth/callback".to_string(),
                ..OidcConfig::default()
            },
            ..AuthConfig::default()
        };
        let oidc_auth = Authenticator::from_config(&oidc_cfg).unwrap();
        let cipher = SessionCipher::from_secret("oidc-cookie-secret").unwrap();
        let cookie_val = cipher
            .seal_session(
                &Principal {
                    uid: "sub-1".to_string(),
                    username: "carol".to_string(),
                    email: None,
                    groups: vec![],
                    is_admin: false,
                },
                3600,
            )
            .unwrap();

        let oidc_app = Router::new()
            .route(
                "/whoami",
                get(|AuthPrincipal(p): AuthPrincipal| async move { p.username }),
            )
            .with_state(oidc_auth);

        let req = Request::builder()
            .uri("/whoami")
            .header("Cookie", format!("keto_session={cookie_val}"))
            .body(Body::empty())
            .unwrap();
        let resp = oidc_app.oneshot(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
    }
}
