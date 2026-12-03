use std::net::SocketAddr;
use std::sync::Arc;

use axum::Router;
use axum::extract::ws::{Message as AxumMsg, WebSocketUpgrade};
use axum::http::{HeaderMap, StatusCode};
use axum::routing::get;
use chrono::{Duration, Utc};
use futures::{SinkExt, StreamExt};
use k8s_openapi::apimachinery::pkg::apis::meta::v1::ObjectMeta;
use keto_auth::{AuthConfig, AuthMode, Authenticator, TrustedProxyConfig};
use keto_crds::{
    DesiredState, ShareGrant, ShareRole, Workspace, WorkspaceOwner, WorkspacePhase, WorkspaceSpec,
    WorkspaceStatus,
};
use keto_proxy::{
    ActivityTracker, CachedWorkspace, InMemoryWorkspaceCache, ProxyConfig, ProxyState, RoutingMode,
    UpstreamCredentials, build_proxy_router,
};
use tokio::net::TcpListener;
use tokio_tungstenite::connect_async;
use tokio_tungstenite::tungstenite::Message as TMsg;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;

async fn spawn_mock_upstream() -> SocketAddr {
    let app = Router::new()
        .route(
            "/whoami-upstream",
            get(|headers: HeaderMap| async move {
                let auth = headers
                    .get("authorization")
                    .and_then(|v| v.to_str().ok())
                    .unwrap_or("")
                    .to_string();
                let leaked_authentik = headers.contains_key("x-authentik-username");
                let cookie = headers
                    .get("cookie")
                    .and_then(|v| v.to_str().ok())
                    .unwrap_or("")
                    .to_string();
                axum::Json(serde_json::json!({
                    "authorization": auth,
                    "leakedAuthentik": leaked_authentik,
                    "cookie": cookie,
                }))
            }),
        )
        .route(
            "/ws",
            get(|headers: HeaderMap, ws: WebSocketUpgrade| async move {
                let auth = headers
                    .get("authorization")
                    .and_then(|v| v.to_str().ok())
                    .unwrap_or("")
                    .to_string();
                ws.on_upgrade(move |mut socket| async move {
                    let _ = socket
                        .send(AxumMsg::Text(format!("auth:{auth}").into()))
                        .await;
                    while let Some(Ok(msg)) = socket.next().await {
                        match msg {
                            AxumMsg::Text(t) => {
                                let _ =
                                    socket.send(AxumMsg::Text(format!("echo:{t}").into())).await;
                            }
                            AxumMsg::Close(_) => break,
                            _ => {}
                        }
                    }
                })
            }),
        );

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    addr
}

async fn spawn_proxy(
    upstream_addr: SocketAddr,
    ws_id: &str,
) -> (SocketAddr, InMemoryWorkspaceCache, ActivityTracker) {
    let auth_cfg = AuthConfig {
        mode: AuthMode::TrustedProxy,
        trusted_proxy: TrustedProxyConfig {
            trusted_cidrs: vec!["127.0.0.1/32".to_string()],
            ..TrustedProxyConfig::default()
        },
        ..AuthConfig::default()
    };
    let authenticator = Authenticator::from_config(&auth_cfg).unwrap();
    let proxy_cfg = ProxyConfig {
        routing_mode: RoutingMode::Both,
        stream_base_domain: "ws.keto.test".to_string(),
        auth: auth_cfg,
        ..ProxyConfig::default()
    };

    let now = Utc::now();
    let ws = Workspace {
        metadata: ObjectMeta {
            name: Some(ws_id.to_string()),
            namespace: Some("keto-system".to_string()),
            ..Default::default()
        },
        spec: WorkspaceSpec {
            template_ref: "debian-desktop".to_string(),
            owner: WorkspaceOwner {
                uid: "u-alice".to_string(),
                username: "alice".to_string(),
            },
            desired_state: DesiredState::Running,
            ephemeral: false,
            pvc_name: None,
            shares: vec![ShareGrant {
                id: "shr-bob".to_string(),
                role: ShareRole::Viewer,
                created_by: "alice".to_string(),
                created_at: Some(now - Duration::minutes(1)),
                expires_at: now + Duration::minutes(30),
                allowed_users: vec!["bob".to_string()],
            }],
            extend_nonce: None,
        },
        status: Some(WorkspaceStatus {
            phase: WorkspacePhase::Ready,
            ..Default::default()
        }),
    };

    let cache = InMemoryWorkspaceCache::new();
    cache.insert(
        ws_id,
        CachedWorkspace {
            workspace: ws,
            upstream_http_base: format!("http://{upstream_addr}"),
            upstream_ws_base: format!("ws://{upstream_addr}"),
            credentials: UpstreamCredentials::Basic {
                username: "keto".to_string(),
                password: "secret-password".to_string(),
            },
        },
    );

    let activity = ActivityTracker::new();
    let state = ProxyState::new(
        proxy_cfg,
        authenticator,
        Arc::new(cache.clone()),
        activity.clone(),
    )
    .unwrap();
    let app = build_proxy_router(state);

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let _ = axum::serve(
            listener,
            app.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .await;
    });

    (addr, cache, activity)
}

#[tokio::test]
async fn proxy_enforces_auth_sanitization_sharing_and_ws_activity() {
    let upstream = spawn_mock_upstream().await;
    let ws_id = "ws-alice-desktop-a1b2";
    let (proxy_addr, _cache, activity) = spawn_proxy(upstream, ws_id).await;
    let client = reqwest::Client::new();

    // 1. Owner HTTP request via path mode succeeds, injects Basic Auth, strips X-authentik-* & keto cookies
    let resp = client
        .get(format!("http://{proxy_addr}/s/{ws_id}/whoami-upstream"))
        .header("X-authentik-username", "alice")
        .header("X-authentik-uid", "u-alice")
        .header("Cookie", "keto_session=secret-cookie; selkies_pref=dark")
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let body: serde_json::Value = resp.json().await.unwrap();
    assert!(
        body["authorization"]
            .as_str()
            .unwrap()
            .starts_with("Basic ")
    );
    assert_eq!(body["leakedAuthentik"], serde_json::json!(false));
    assert_eq!(body["cookie"], serde_json::json!("selkies_pref=dark"));

    // 2. Unauthorized user (charlie) gets 403 Forbidden (both path & subdomain modes)
    let resp_forbidden = client
        .get(format!("http://{proxy_addr}/s/{ws_id}/whoami-upstream"))
        .header("X-authentik-username", "charlie")
        .header("X-authentik-uid", "u-charlie")
        .send()
        .await
        .unwrap();
    assert_eq!(resp_forbidden.status(), StatusCode::FORBIDDEN);

    let resp_sub_forbidden = client
        .get(format!("http://{proxy_addr}/whoami-upstream"))
        .header("Host", format!("{ws_id}.ws.keto.test"))
        .header("X-authentik-username", "charlie")
        .header("X-authentik-uid", "u-charlie")
        .send()
        .await
        .unwrap();
    assert_eq!(resp_sub_forbidden.status(), StatusCode::FORBIDDEN);

    // 3. Authorized share user (bob) with valid share token succeeds and receives share cookie
    let resp_share = client
        .get(format!(
            "http://{proxy_addr}/s/{ws_id}/whoami-upstream?share=shr-bob"
        ))
        .header("X-authentik-username", "bob")
        .header("X-authentik-uid", "u-bob")
        .send()
        .await
        .unwrap();
    assert_eq!(resp_share.status(), StatusCode::OK);

    // Wrong user presenting bob's share token gets 403
    let resp_wrong_share_user = client
        .get(format!(
            "http://{proxy_addr}/s/{ws_id}/whoami-upstream?share=shr-bob"
        ))
        .header("X-authentik-username", "charlie")
        .header("X-authentik-uid", "u-charlie")
        .send()
        .await
        .unwrap();
    assert_eq!(resp_wrong_share_user.status(), StatusCode::FORBIDDEN);

    // 4. WebSocket tunneling works in subdomain mode and tracks activeConnections accurately
    let mut ws_req = format!("ws://{proxy_addr}/ws")
        .into_client_request()
        .unwrap();
    ws_req
        .headers_mut()
        .insert("Host", format!("{ws_id}.ws.keto.test").parse().unwrap());
    ws_req
        .headers_mut()
        .insert("X-authentik-username", "alice".parse().unwrap());
    ws_req
        .headers_mut()
        .insert("X-authentik-uid", "u-alice".parse().unwrap());

    let (mut ws_stream, _) = connect_async(ws_req).await.unwrap();
    // Read initial greeting containing injected Basic Auth header from upstream
    let first = ws_stream.next().await.unwrap().unwrap();
    let first_text = first.into_text().unwrap();
    assert!(first_text.starts_with("auth:Basic "));
    assert_eq!(activity.active_connections(ws_id), 1);

    ws_stream
        .send(TMsg::Text("ping-selkies".into()))
        .await
        .unwrap();
    let reply = ws_stream.next().await.unwrap().unwrap();
    assert_eq!(reply.into_text().unwrap(), "echo:ping-selkies");

    ws_stream.close(None).await.unwrap();
    drop(ws_stream);

    // Give server task a brief tick to finish ConnectionGuard drop
    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    assert_eq!(activity.active_connections(ws_id), 0);
}
