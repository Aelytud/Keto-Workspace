use std::time::Duration;

use keto_crds::{ShareGrant, ShareRole};
use serde::Serialize;
use tracing::warn;

/// Token table entry pushed to Selkies 2.x `POST /api/tokens`.
#[derive(Debug, Serialize)]
struct SelkiesTokenEntry<'a> {
    token: &'a str,
    role: &'a str,
    mk_control: bool,
}

#[derive(Debug, Serialize)]
struct SelkiesTokensPayload<'a> {
    tokens: Vec<SelkiesTokenEntry<'a>>,
}

/// Client for synchronizing Selkies 2.x role tokens (`viewer` / `controller`) via `POST /api/tokens`.
#[derive(Clone)]
pub struct SelkiesTokenClient {
    http: reqwest::Client,
}

impl Default for SelkiesTokenClient {
    fn default() -> Self {
        Self::new()
    }
}

impl SelkiesTokenClient {
    #[must_use]
    pub fn new() -> Self {
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(5))
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .unwrap_or_default();
        Self { http }
    }

    /// Synchronizes the owner's controller token (if present) and all active share grants
    /// with Selkies `POST /api/tokens`.
    pub async fn sync_tokens(
        &self,
        service_base_url: &str,
        master_token: &str,
        owner_token: Option<&str>,
        shares: &[ShareGrant],
    ) -> anyhow::Result<()> {
        let now = chrono::Utc::now();
        let mut entries: Vec<SelkiesTokenEntry<'_>> = Vec::with_capacity(shares.len() + 1);

        if let Some(tok) = owner_token
            && !tok.is_empty()
        {
            entries.push(SelkiesTokenEntry {
                token: tok,
                role: "controller",
                mk_control: true,
            });
        }

        for s in shares.iter().filter(|s| s.expires_at > now) {
            entries.push(SelkiesTokenEntry {
                token: &s.id,
                role: match s.role {
                    ShareRole::Viewer => "viewer",
                    ShareRole::Controller => "controller",
                },
                mk_control: s.role == ShareRole::Controller,
            });
        }

        let url = format!("{}/api/tokens", service_base_url.trim_end_matches('/'));
        let resp = self
            .http
            .post(&url)
            .bearer_auth(master_token)
            .json(&SelkiesTokensPayload { tokens: entries })
            .send()
            .await?;

        if !resp.status().is_success() {
            let status = resp.status();
            let text = resp.text().await.unwrap_or_default();
            warn!(%url, %status, body = %text, "Selkies /api/tokens sync returned non-success status");
            anyhow::bail!("Selkies /api/tokens returned {status}: {text}");
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use axum::Router;
    use axum::extract::State;
    use axum::http::{HeaderMap, StatusCode};
    use axum::routing::post;
    use chrono::{Duration, Utc};
    use tokio::net::TcpListener;

    use super::*;

    #[tokio::test]
    async fn sync_tokens_sends_owner_controller_and_filters_expired_shares() {
        type CapturedTokens = Arc<Mutex<Option<(String, serde_json::Value)>>>;

        let captured: CapturedTokens = Arc::new(Mutex::new(None));
        let cap_clone = captured.clone();

        let app = Router::new()
            .route(
                "/api/tokens",
                post(
                    |State(store): State<CapturedTokens>,
                     headers: HeaderMap,
                     axum::Json(body): axum::Json<serde_json::Value>| async move {
                        let auth = headers
                            .get("authorization")
                            .and_then(|v| v.to_str().ok())
                            .unwrap_or("")
                            .to_string();
                        *store.lock().unwrap() = Some((auth, body));
                        StatusCode::OK
                    },
                ),
            )
            .with_state(cap_clone);

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });

        let now = Utc::now();
        let shares = vec![
            ShareGrant {
                id: "shr-viewer".to_string(),
                role: ShareRole::Viewer,
                created_by: "alice".to_string(),
                created_at: Some(now - Duration::minutes(1)),
                expires_at: now + Duration::minutes(30),
                allowed_users: vec![],
            },
            ShareGrant {
                id: "shr-ctrl".to_string(),
                role: ShareRole::Controller,
                created_by: "alice".to_string(),
                created_at: Some(now - Duration::minutes(1)),
                expires_at: now + Duration::minutes(30),
                allowed_users: vec![],
            },
            ShareGrant {
                id: "shr-expired".to_string(),
                role: ShareRole::Controller,
                created_by: "alice".to_string(),
                created_at: Some(now - Duration::hours(2)),
                expires_at: now - Duration::minutes(5),
                allowed_users: vec![],
            },
        ];

        let client = SelkiesTokenClient::new();
        client
            .sync_tokens(
                &format!("http://{addr}"),
                "master-secret-123",
                Some("own-alice-1"),
                &shares,
            )
            .await
            .unwrap();

        let (auth_hdr, payload) = captured.lock().unwrap().take().unwrap();
        assert_eq!(auth_hdr, "Bearer master-secret-123");
        let tokens = payload["tokens"].as_array().unwrap();
        assert_eq!(tokens.len(), 3);
        assert_eq!(tokens[0]["token"], "own-alice-1");
        assert_eq!(tokens[0]["role"], "controller");
        assert_eq!(tokens[0]["mk_control"], true);
        assert_eq!(tokens[1]["token"], "shr-viewer");
        assert_eq!(tokens[1]["role"], "viewer");
        assert_eq!(tokens[1]["mk_control"], false);
        assert_eq!(tokens[2]["token"], "shr-ctrl");
        assert_eq!(tokens[2]["mk_control"], true);
    }
}
