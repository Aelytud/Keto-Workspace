use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::body::Body;
use axum::extract::ws::{
    Message as AxumWsMsg, Utf8Bytes as AxumUtf8Bytes, WebSocket, WebSocketUpgrade,
};
use axum::extract::{ConnectInfo, FromRequestParts, Request, State};
use axum::http::header::{self, HeaderName, HeaderValue};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64_STANDARD;
use chrono::Utc;
use futures::{SinkExt, StreamExt};
use keto_core::Config;
use kronos_auth::Auth;
use kronos_http::{ApiError, CancellationToken};
use metrics::{Counter, counter};
use reqwest::Client as HttpClient;
use tokio_tungstenite::connect_async;
use tokio_tungstenite::tungstenite::Message as TungsteniteMsg;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tracing::{debug, info, warn};

use crate::activity::{ActivityReporter, ActivityTracker};
use crate::authz::{AuthzError, authorize_access};
use crate::cache::{CachedWorkspace, UpstreamCredentials, WorkspaceLookup};
use crate::routing::{MatchedRoutingMode, RouteTarget, extract_share_token, extract_target};

const HOP_BY_HOP_HEADERS: &[&str] = &[
    "connection",
    "keep-alive",
    "proxy-authenticate",
    "proxy-authorization",
    "te",
    "trailers",
    "transfer-encoding",
    "upgrade",
    "proxy-connection",
];

/// Shared application state for `keto-proxy`.
#[derive(Clone)]
pub struct ProxyState {
    pub config: Arc<Config>,
    pub auth: Auth,
    pub lookup: Arc<dyn WorkspaceLookup>,
    pub activity: ActivityTracker,
    pub http_client: HttpClient,
}

impl ProxyState {
    /// Constructs a [`ProxyState`] with a custom `reqwest` client (disabling automatic redirects).
    pub fn new(
        config: Arc<Config>,
        auth: Auth,
        lookup: Arc<dyn WorkspaceLookup>,
        activity: ActivityTracker,
    ) -> anyhow::Result<Self> {
        let http_client = HttpClient::builder()
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(Duration::from_secs(10))
            .build()?;

        Ok(Self {
            config,
            auth,
            lookup,
            activity,
            http_client,
        })
    }
}

/// Builds the stream proxy router (HTTP + WebSocket fallback handler).
pub fn build_proxy_router(state: ProxyState) -> Router {
    Router::new().fallback(proxy_handler).with_state(state)
}

/// Runs the stream proxy listener (`proxy.bind`) and the activity flush loop until `shutdown`,
/// then flushes activity one last time. Health and metrics are served by the admin listener.
pub async fn run_proxy(
    state: ProxyState,
    reporter: Arc<dyn ActivityReporter>,
    shutdown: CancellationToken,
) -> anyhow::Result<()> {
    let bind = state.config.proxy.bind;
    let flush_interval =
        Duration::from_secs(state.config.proxy.activity_flush_interval_secs.max(1));
    let flush_tracker = state.activity.clone();
    let final_flush_tracker = state.activity.clone();

    let app = build_proxy_router(state);
    let listener = tokio::net::TcpListener::bind(bind)
        .await
        .map_err(|e| anyhow::anyhow!("failed to bind proxy.bind {bind}: {e}"))?;
    info!(%bind, "stream proxy listening");

    let proxy_srv = axum::serve(
        listener,
        app.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(shutdown.clone().cancelled_owned());

    let flush_reporter = reporter.clone();
    let flush_shutdown = shutdown.clone();
    let flush_task = async move {
        let mut ticker = tokio::time::interval(flush_interval);
        loop {
            tokio::select! {
                _ = ticker.tick() => {
                    flush_tracker.flush_dirty(flush_reporter.as_ref()).await;
                }
                () = flush_shutdown.cancelled() => break,
            }
        }
    };

    let (proxy_res, ()) = tokio::join!(proxy_srv.into_future(), flush_task);
    proxy_res?;

    final_flush_tracker.flush_dirty(reporter.as_ref()).await;
    Ok(())
}

async fn proxy_handler(State(state): State<ProxyState>, req: Request) -> Response {
    counter!("keto_proxy_requests_total").increment(1);

    let (mut parts, body) = req.into_parts();
    let peer_ip = parts
        .extensions
        .get::<ConnectInfo<SocketAddr>>()
        .map(|ci| ci.0.ip());

    let principal = match state.auth.authenticate(&parts.headers, peer_ip).await {
        Ok(Some(p)) => p,
        Ok(None) => {
            return ApiError::unauthorized("sign in to access this workspace").into_response();
        }
        Err(err) => return err.into_response(),
    };

    let target = match extract_target(
        state.config.proxy.routing_mode,
        &state.config.streams.base_domain,
        &parts.headers,
        &parts.uri,
    ) {
        Some(RouteTarget::RedirectToTrailingSlash { location }) => {
            return Redirect::temporary(&location).into_response();
        }
        Some(t) => t,
        None => {
            return ApiError::new(StatusCode::NOT_FOUND, "unknown_route")
                .detail("no workspace matched the subdomain or /s/<workspace-id>/ route")
                .into_response();
        }
    };

    let RouteTarget::Workspace {
        workspace_id,
        upstream_path_and_query,
        matched_mode,
    } = target
    else {
        unreachable!();
    };

    let Some(cached) = state.lookup.get(&workspace_id).await else {
        return ApiError::new(StatusCode::NOT_FOUND, "workspace_not_found")
            .detail(format!("workspace '{workspace_id}' not found"))
            .into_response();
    };

    let share_token = extract_share_token(&parts.headers, &parts.uri, &workspace_id);
    if let Err(err) = authorize_access(
        &principal,
        &cached.workspace,
        share_token.as_deref(),
        Utc::now(),
    ) {
        counter!("keto_proxy_authz_denied_total").increment(1);
        return authz_error_response(&err);
    }

    let is_query_share = parts
        .uri
        .query()
        .is_some_and(|q| q.split('&').any(|kv| kv.starts_with("share=")));

    let is_ws_request = parts
        .headers
        .get(header::UPGRADE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.eq_ignore_ascii_case("websocket"));

    if is_ws_request {
        let upgrade = match WebSocketUpgrade::from_request_parts(&mut parts, &state).await {
            Ok(u) => u,
            Err(err) => return err.into_response(),
        };
        let upstream_ws_url = format!("{}{}", cached.upstream_ws_base, upstream_path_and_query);
        let ws_req = match build_upstream_ws_request(
            &upstream_ws_url,
            &parts.headers,
            &cached,
            &state.auth,
        ) {
            Ok(r) => r,
            Err(err) => {
                warn!(workspace = %workspace_id, error = %err, "failed to prepare upstream WS request");
                return (
                    StatusCode::BAD_GATEWAY,
                    "Failed to prepare upstream WebSocket",
                )
                    .into_response();
            }
        };

        let tracker = state.activity.clone();
        let ws_id = workspace_id.clone();

        return upgrade.on_upgrade(move |client_socket| async move {
            let _guard = tracker.connect(&ws_id);
            if let Err(err) = tunnel_websocket(client_socket, ws_req, &ws_id).await {
                debug!(workspace = %ws_id, error = %err, "websocket tunnel closed");
            }
        });
    }

    state.activity.touch(&workspace_id);

    let req = Request::from_parts(parts, body);
    let mut resp = forward_http(&state, req, &cached, &upstream_path_and_query).await;
    if is_query_share && let Some(ref token) = share_token {
        let cookie_path = match matched_mode {
            MatchedRoutingMode::Path => format!("/s/{workspace_id}/"),
            MatchedRoutingMode::Subdomain => "/".to_string(),
        };
        let cookie_val = format!(
            "keto_share_{workspace_id}={token}; Path={cookie_path}; HttpOnly; SameSite=Lax"
        );
        if let Ok(hdr_val) = HeaderValue::from_str(&cookie_val) {
            resp.headers_mut().append(header::SET_COOKIE, hdr_val);
        }
    }
    resp
}

async fn forward_http(
    state: &ProxyState,
    req: Request,
    cached: &CachedWorkspace,
    upstream_path_and_query: &str,
) -> Response {
    let upstream_url = format!("{}{}", cached.upstream_http_base, upstream_path_and_query);
    let method = reqwest::Method::from_bytes(req.method().as_str().as_bytes())
        .unwrap_or(reqwest::Method::GET);

    let mut upstream_req = state.http_client.request(method, &upstream_url);
    let sanitized_headers =
        sanitize_upstream_headers(req.headers(), &cached.credentials, &state.auth);
    for (name, value) in &sanitized_headers {
        if let (Ok(rname), Ok(rval)) = (
            HeaderName::from_bytes(name.as_str().as_bytes()),
            HeaderValue::from_bytes(value.as_bytes()),
        ) {
            upstream_req = upstream_req.header(rname, rval);
        }
    }

    let body_stream = req.into_body().into_data_stream();
    upstream_req = upstream_req.body(reqwest::Body::wrap_stream(body_stream));

    let upstream_resp = match upstream_req.send().await {
        Ok(r) => r,
        Err(err) => {
            warn!(error = %err, url = %upstream_url, "upstream HTTP proxy request failed");
            return (StatusCode::BAD_GATEWAY, "Workspace upstream unreachable").into_response();
        }
    };

    let status =
        StatusCode::from_u16(upstream_resp.status().as_u16()).unwrap_or(StatusCode::BAD_GATEWAY);
    let mut builder = Response::builder().status(status);
    for (name, value) in upstream_resp.headers() {
        let lower = name.as_str().to_ascii_lowercase();
        if HOP_BY_HOP_HEADERS.contains(&lower.as_str()) {
            continue;
        }
        if let (Ok(aname), Ok(aval)) = (
            HeaderName::from_bytes(name.as_str().as_bytes()),
            HeaderValue::from_bytes(value.as_bytes()),
        ) {
            builder = builder.header(aname, aval);
        }
    }

    let tx_counter: Counter =
        counter!("keto_proxy_bytes_transferred_total", "direction" => "outbound");
    let stream = upstream_resp.bytes_stream().map(move |chunk| {
        if let Ok(ref bytes) = chunk {
            tx_counter.increment(bytes.len() as u64);
        }
        chunk.map_err(std::io::Error::other)
    });

    builder
        .body(Body::from_stream(stream))
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}

fn build_upstream_ws_request(
    upstream_ws_url: &str,
    inbound_headers: &HeaderMap,
    cached: &CachedWorkspace,
    auth: &Auth,
) -> anyhow::Result<tokio_tungstenite::tungstenite::http::Request<()>> {
    let mut ws_req = upstream_ws_url.into_client_request()?;
    let sanitized = sanitize_upstream_headers(inbound_headers, &cached.credentials, auth);

    for (name, value) in &sanitized {
        if let (Ok(tname), Ok(tval)) = (
            HeaderName::from_bytes(name.as_str().as_bytes()),
            HeaderValue::from_bytes(value.as_bytes()),
        ) {
            ws_req.headers_mut().insert(tname, tval);
        }
    }
    if let Some(proto) = inbound_headers.get(header::SEC_WEBSOCKET_PROTOCOL)
        && let Ok(tval) = HeaderValue::from_bytes(proto.as_bytes())
    {
        ws_req
            .headers_mut()
            .insert(header::SEC_WEBSOCKET_PROTOCOL, tval);
    }

    Ok(ws_req)
}

async fn tunnel_websocket(
    client_ws: WebSocket,
    upstream_req: tokio_tungstenite::tungstenite::http::Request<()>,
    workspace_id: &str,
) -> anyhow::Result<()> {
    let (upstream_ws, _) = connect_async(upstream_req).await?;
    let (mut client_tx, mut client_rx) = client_ws.split();
    let (mut upstream_tx, mut upstream_rx) = upstream_ws.split();

    let in_bytes = counter!("keto_proxy_bytes_transferred_total", "direction" => "inbound");
    let out_bytes = counter!("keto_proxy_bytes_transferred_total", "direction" => "outbound");

    let client_to_upstream = async {
        while let Some(msg_res) = client_rx.next().await {
            let msg = match msg_res {
                Ok(m) => m,
                Err(err) => return Err(anyhow::anyhow!("client ws read error: {err}")),
            };
            in_bytes.increment(axum_msg_len(&msg) as u64);
            let converted = axum_to_tungstenite(msg);
            let is_close = matches!(converted, TungsteniteMsg::Close(_));
            upstream_tx.send(converted).await?;
            if is_close {
                break;
            }
        }
        Ok::<(), anyhow::Error>(())
    };

    let upstream_to_client = async {
        while let Some(msg_res) = upstream_rx.next().await {
            let msg = match msg_res {
                Ok(m) => m,
                Err(err) => return Err(anyhow::anyhow!("upstream ws read error: {err}")),
            };
            out_bytes.increment(tungstenite_msg_len(&msg) as u64);
            if let Some(converted) = tungstenite_to_axum(msg) {
                let is_close = matches!(converted, AxumWsMsg::Close(_));
                client_tx.send(converted).await?;
                if is_close {
                    break;
                }
            }
        }
        Ok::<(), anyhow::Error>(())
    };

    tokio::select! {
        r = client_to_upstream => {
            if let Err(err) = r {
                debug!(workspace = workspace_id, error = %err, "client->upstream loop ended");
            }
        }
        r = upstream_to_client => {
            if let Err(err) = r {
                debug!(workspace = workspace_id, error = %err, "upstream->client loop ended");
            }
        }
    }

    Ok(())
}

fn axum_msg_len(msg: &AxumWsMsg) -> usize {
    match msg {
        AxumWsMsg::Text(t) => t.len(),
        AxumWsMsg::Binary(b) | AxumWsMsg::Ping(b) | AxumWsMsg::Pong(b) => b.len(),
        AxumWsMsg::Close(_) => 0,
    }
}

fn tungstenite_msg_len(msg: &TungsteniteMsg) -> usize {
    match msg {
        TungsteniteMsg::Text(t) => t.len(),
        TungsteniteMsg::Binary(b) | TungsteniteMsg::Ping(b) | TungsteniteMsg::Pong(b) => b.len(),
        TungsteniteMsg::Close(_) | TungsteniteMsg::Frame(_) => 0,
    }
}

fn axum_to_tungstenite(msg: AxumWsMsg) -> TungsteniteMsg {
    match msg {
        AxumWsMsg::Text(t) => TungsteniteMsg::Text(t.as_str().into()),
        AxumWsMsg::Binary(b) => TungsteniteMsg::Binary(b),
        AxumWsMsg::Ping(p) => TungsteniteMsg::Ping(p),
        AxumWsMsg::Pong(p) => TungsteniteMsg::Pong(p),
        AxumWsMsg::Close(_) => TungsteniteMsg::Close(None),
    }
}

fn tungstenite_to_axum(msg: TungsteniteMsg) -> Option<AxumWsMsg> {
    match msg {
        TungsteniteMsg::Text(t) => Some(AxumWsMsg::Text(AxumUtf8Bytes::from(t.as_str()))),
        TungsteniteMsg::Binary(b) => Some(AxumWsMsg::Binary(b)),
        TungsteniteMsg::Ping(p) => Some(AxumWsMsg::Ping(p)),
        TungsteniteMsg::Pong(p) => Some(AxumWsMsg::Pong(p)),
        TungsteniteMsg::Close(_) => Some(AxumWsMsg::Close(None)),
        TungsteniteMsg::Frame(_) => None,
    }
}

/// Strips hop-by-hop headers, identity headers, Kronos auth cookies and share credentials,
/// then injects only the per-session upstream credential.
#[must_use]
pub fn sanitize_upstream_headers(
    inbound: &HeaderMap,
    credentials: &UpstreamCredentials,
    auth: &Auth,
) -> HeaderMap {
    let mut out = HeaderMap::new();
    let identity_headers = auth.identity_headers();

    for (name, value) in inbound {
        let lower = name.as_str().to_ascii_lowercase();
        if HOP_BY_HOP_HEADERS.contains(&lower.as_str())
            || lower == "host"
            || lower == "x-keto-share"
            || lower.starts_with("x-authentik-")
            || lower.starts_with("sec-websocket-")
            || identity_headers.contains(&lower)
        {
            continue;
        }

        if lower == "cookie" {
            if let Ok(raw) = value.to_str() {
                let filtered: Vec<&str> = raw
                    .split(';')
                    .map(str::trim)
                    .filter(|pair| {
                        let key = pair.split('=').next().unwrap_or("").trim();
                        !key.is_empty()
                            && !auth.is_auth_cookie(key)
                            && !key.starts_with("keto_share_")
                    })
                    .collect();
                if !filtered.is_empty()
                    && let Ok(val) = HeaderValue::from_str(&filtered.join("; "))
                {
                    out.insert(header::COOKIE, val);
                }
            }
            continue;
        }

        out.append(name.clone(), value.clone());
    }

    if let UpstreamCredentials::Basic { username, password } = credentials {
        let encoded = BASE64_STANDARD.encode(format!("{username}:{password}"));
        if let Ok(val) = HeaderValue::from_str(&format!("Basic {encoded}")) {
            out.insert(header::AUTHORIZATION, val);
        }
    }

    out
}

fn authz_error_response(err: &AuthzError) -> Response {
    let api = match err {
        AuthzError::WorkspaceNotReady(..) => {
            ApiError::new(StatusCode::SERVICE_UNAVAILABLE, "workspace_not_ready")
        }
        AuthzError::Forbidden(..) | AuthzError::ShareExpired(_) => {
            ApiError::new(StatusCode::FORBIDDEN, "forbidden")
        }
    };
    api.detail(err.to_string()).into_response()
}
