use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::body::Body;
use axum::extract::ws::{
    CloseFrame as AxumCloseFrame, Message as AxumWsMsg, Utf8Bytes as AxumUtf8Bytes, WebSocket,
    WebSocketUpgrade,
};
use axum::extract::{ConnectInfo, FromRequestParts, Request, State};
use axum::http::header::{self, HeaderName, HeaderValue};
use axum::http::{HeaderMap, Method, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64_STANDARD;
use chrono::Utc;
use futures::{SinkExt, StreamExt};
use keto_core::{Config, ShareRole};
use kronos_auth::Auth;
use kronos_http::{ApiError, CancellationToken};
use metrics::{Counter, counter};
use reqwest::Client as HttpClient;
use tokio_tungstenite::connect_async_tls_with_config;
use tokio_tungstenite::tungstenite::Message as TungsteniteMsg;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::protocol::CloseFrame as TungsteniteCloseFrame;
use tokio_tungstenite::tungstenite::protocol::frame::coding::CloseCode;
use tracing::{debug, info, warn};

use crate::activity::{ActivityReporter, ActivityTracker};
use crate::authz::{AccessGrant, AuthzError, authorize_access};
use crate::cache::{CachedWorkspace, UpstreamCredentials, WorkspaceLookup};
use crate::routing::{
    MatchedRoutingMode, RouteTarget, extract_share_token, extract_target, strip_share_query_param,
};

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

/// With path routing Keto's own stream panel replaces Selkies' chrome, which the operator turns
/// off with `SELKIES_UI_SHOW_SIDEBAR=false`. Selkies only learns that setting over the WebSocket
/// once the stream is up and draws its sidebar until then, so it would flash and hide late. This
/// rule goes into the page itself and keeps the chrome (`#dashboard-root`, Selkies 2.3) hidden from
/// the first paint; notices and file dialogs live outside it and stay.
const STREAM_PAGE_STYLE: &str = "<style id=\"keto-stream-chrome\">#dashboard-root,#status-display{display:none!important}</style>";

/// Largest HTML page the proxy buffers to add [`STREAM_PAGE_STYLE`]; bigger ones pass unchanged.
const MAX_INJECT_HTML_BYTES: usize = 2 * 1024 * 1024;

/// Puts `style` right after the opening `<head>` tag, or at the start when there is none.
fn inject_head_style(html: &str, style: &str) -> String {
    let lower = html.to_ascii_lowercase();
    let at = lower
        .find("<head")
        .and_then(|i| lower[i..].find('>').map(|j| i + j + 1))
        .unwrap_or(0);
    let mut out = String::with_capacity(html.len() + style.len());
    out.push_str(&html[..at]);
    out.push_str(style);
    out.push_str(&html[at..]);
    out
}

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
    /// Constructs a [`ProxyState`] with a custom `reqwest` client (disabling automatic redirects
    /// and allowing self-signed in-cluster upstream TLS certificates).
    pub fn new(
        config: Arc<Config>,
        auth: Auth,
        lookup: Arc<dyn WorkspaceLookup>,
        activity: ActivityTracker,
    ) -> anyhow::Result<Self> {
        let http_client = HttpClient::builder()
            .redirect(reqwest::redirect::Policy::none())
            .danger_accept_invalid_certs(true)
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
    let grant = match authorize_access(
        &principal,
        &cached.workspace,
        share_token.as_deref(),
        Utc::now(),
    ) {
        Ok(g) => g,
        Err(err) => {
            counter!("keto_proxy_authz_denied_total").increment(1);
            return authz_error_response(&err, &parts.headers);
        }
    };

    let read_only_viewer =
        matches!(
            grant,
            AccessGrant::Shared {
                role: ShareRole::Viewer,
                ..
            }
        ) && !matches!(cached.credentials, UpstreamCredentials::TokenMode { .. });

    let clean_upstream_path = strip_share_query_param(&upstream_path_and_query);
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
        let requested_protocols: Vec<String> = parts
            .headers
            .get_all(header::SEC_WEBSOCKET_PROTOCOL)
            .iter()
            .filter_map(|v| v.to_str().ok())
            .flat_map(|s| s.split(','))
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();

        let upgrade = match WebSocketUpgrade::from_request_parts(&mut parts, &state).await {
            Ok(u) => u,
            Err(err) => return err.into_response(),
        };
        let upgrade = if requested_protocols.is_empty() {
            upgrade
        } else {
            upgrade.protocols(requested_protocols)
        };

        let upstream_ws_url = format!("{}{}", cached.upstream_ws_base, clean_upstream_path);
        let ws_req = match build_upstream_ws_request(
            &upstream_ws_url,
            &parts.headers,
            &cached,
            &state.auth,
            matched_mode,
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
        let lookup = state.lookup.clone();
        let ws_id = workspace_id.clone();

        return upgrade.on_upgrade(move |client_socket| async move {
            let _guard = tracker.connect(&ws_id);
            if let Err(err) = tunnel_websocket(
                client_socket,
                ws_req,
                &ws_id,
                grant,
                lookup,
                read_only_viewer,
            )
            .await
            {
                debug!(workspace = %ws_id, error = %err, "websocket tunnel closed");
            }
        });
    }

    if read_only_viewer
        && matches!(
            parts.method,
            Method::POST | Method::PUT | Method::PATCH | Method::DELETE
        )
    {
        return ApiError::forbidden("viewer share links are read-only").into_response();
    }

    state.activity.touch(&workspace_id);

    let secure_cookie = state.config.streams.scheme.eq_ignore_ascii_case("https")
        || parts
            .headers
            .get("x-forwarded-proto")
            .and_then(|v| v.to_str().ok())
            .is_some_and(|v| v.eq_ignore_ascii_case("https"));

    let req = Request::from_parts(parts, body);
    let mut resp = forward_http(
        &state,
        req,
        &cached,
        &clean_upstream_path,
        &workspace_id,
        matched_mode,
    )
    .await;
    if is_query_share && let Some(ref token) = share_token {
        let cookie_path = match matched_mode {
            MatchedRoutingMode::Path => format!("/s/{workspace_id}/"),
            MatchedRoutingMode::Subdomain => "/".to_string(),
        };
        let secure_attr = if secure_cookie { "; Secure" } else { "" };
        let cookie_val = format!(
            "keto_share_{workspace_id}={token}; Path={cookie_path}; HttpOnly; SameSite=Lax{secure_attr}"
        );
        if let Ok(hdr_val) = HeaderValue::from_str(&cookie_val) {
            resp.headers_mut().append(header::SET_COOKIE, hdr_val);
        }
    }
    resp
}

/// Connection retries for body-less requests: 250 ms, 500 ms, ... about 5 s in total.
const UPSTREAM_CONNECT_RETRIES: u32 = 6;

/// The answer when the workspace cannot be reached. A page load gets a small page that tries
/// again by itself, so a desktop that is still coming up appears without a manual reload.
fn upstream_unreachable(wants_html: bool) -> Response {
    if !wants_html {
        return (StatusCode::BAD_GATEWAY, "Workspace upstream unreachable").into_response();
    }
    let page = r#"<!doctype html><html lang="en"><head><meta charset="utf-8"><meta http-equiv="refresh" content="3"><meta name="viewport" content="width=device-width"><title>Connecting</title><style>html{color-scheme:dark light;background:#0f1012;color:#c9cbd1;font:15px/1.5 system-ui,sans-serif}body{display:grid;place-items:center;min-height:100vh;margin:0}p{margin:0}p+p{color:#7d818a;font-size:13px}</style></head><body><div><p>Connecting to your desktop</p><p>This page tries again every few seconds.</p></div></body></html>"#;
    let mut resp = (StatusCode::BAD_GATEWAY, page).into_response();
    resp.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("text/html; charset=utf-8"),
    );
    resp
}

async fn forward_http(
    state: &ProxyState,
    req: Request,
    cached: &CachedWorkspace,
    upstream_path_and_query: &str,
    workspace_id: &str,
    matched_mode: MatchedRoutingMode,
) -> Response {
    let upstream_url = format!("{}{}", cached.upstream_http_base, upstream_path_and_query);
    let method = Method::from_bytes(req.method().as_str().as_bytes()).unwrap_or(Method::GET);

    let sanitized_headers = sanitize_upstream_headers_for_target(
        req.headers(),
        &cached.credentials,
        &state.auth,
        (matched_mode == MatchedRoutingMode::Path).then_some(cached.upstream_http_base.as_str()),
    );
    let mut headers = HeaderMap::new();
    for (name, value) in &sanitized_headers {
        if let (Ok(rname), Ok(rval)) = (
            HeaderName::from_bytes(name.as_str().as_bytes()),
            HeaderValue::from_bytes(value.as_bytes()),
        ) {
            headers.append(rname, rval);
        }
    }
    let wants_html = req
        .headers()
        .get(header::ACCEPT)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.contains("text/html"));
    // The stream page gets STREAM_PAGE_STYLE; ask for it uncompressed so it can be edited.
    let inject_style = matched_mode == MatchedRoutingMode::Path && wants_html;
    if inject_style {
        headers.insert(
            header::ACCEPT_ENCODING,
            HeaderValue::from_static("identity"),
        );
    }

    // A workspace turns Ready the moment Selkies answers inside the pod, but the network path
    // from the proxy (service, policy) can lag that by a moment, and the browser opens the
    // stream right then. Requests without a body are retried on connection errors for a few
    // seconds instead of failing the first page load.
    let retryable = method == Method::GET || method == Method::HEAD;
    let mut body = Some(req.into_body());
    let mut attempt = 0u32;
    let upstream_resp = loop {
        let mut upstream_req = state
            .http_client
            .request(method.clone(), &upstream_url)
            .headers(headers.clone());
        if let Some(b) = body.take().filter(|_| !retryable) {
            upstream_req = upstream_req.body(reqwest::Body::wrap_stream(b.into_data_stream()));
        }
        match upstream_req.send().await {
            Ok(r) => break r,
            Err(err) if retryable && err.is_connect() && attempt < UPSTREAM_CONNECT_RETRIES => {
                attempt += 1;
                debug!(error = %err, attempt, url = %upstream_url, "upstream not reachable yet, retrying");
                tokio::time::sleep(Duration::from_millis(250 * u64::from(attempt))).await;
            }
            Err(err) => {
                warn!(error = %err, url = %upstream_url, "upstream HTTP proxy request failed");
                return upstream_unreachable(wants_html);
            }
        }
    };

    let status =
        StatusCode::from_u16(upstream_resp.status().as_u16()).unwrap_or(StatusCode::BAD_GATEWAY);
    let mut builder = Response::builder().status(status);
    let path_prefix = format!("/s/{workspace_id}/");
    for (name, value) in upstream_resp.headers() {
        let lower = name.as_str().to_ascii_lowercase();
        if HOP_BY_HOP_HEADERS.contains(&lower.as_str()) {
            continue;
        }

        let rewritten_val: Option<HeaderValue> =
            if matched_mode == MatchedRoutingMode::Path && lower == "location" {
                value.to_str().ok().and_then(|loc| {
                    if loc.starts_with('/') && !loc.starts_with(&path_prefix) {
                        HeaderValue::from_str(&format!("/s/{workspace_id}{loc}")).ok()
                    } else {
                        None
                    }
                })
            } else if matched_mode == MatchedRoutingMode::Path && lower == "set-cookie" {
                value.to_str().ok().and_then(|sc| {
                    rewrite_set_cookie_path(sc, &path_prefix)
                        .and_then(|r| HeaderValue::from_str(&r).ok())
                })
            } else {
                None
            };

        if let Some(aval) = rewritten_val {
            builder = builder.header(name.clone(), aval);
        } else if let (Ok(aname), Ok(aval)) = (
            HeaderName::from_bytes(name.as_str().as_bytes()),
            HeaderValue::from_bytes(value.as_bytes()),
        ) {
            builder = builder.header(aname, aval);
        }
    }

    let tx_counter: Counter =
        counter!("keto_proxy_bytes_transferred_total", "direction" => "outbound");

    let is_plain_html = upstream_resp
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.starts_with("text/html"))
        && upstream_resp
            .headers()
            .get(header::CONTENT_ENCODING)
            .is_none_or(|v| v.as_bytes().eq_ignore_ascii_case(b"identity"))
        && upstream_resp
            .content_length()
            .is_none_or(|n| n <= MAX_INJECT_HTML_BYTES as u64);
    if inject_style && status.is_success() && is_plain_html {
        return match upstream_resp.bytes().await {
            Ok(bytes) => {
                let body = match std::str::from_utf8(&bytes) {
                    Ok(html) if bytes.len() <= MAX_INJECT_HTML_BYTES => {
                        inject_head_style(html, STREAM_PAGE_STYLE).into_bytes()
                    }
                    _ => bytes.to_vec(),
                };
                tx_counter.increment(body.len() as u64);
                if let Some(h) = builder.headers_mut() {
                    h.remove(header::CONTENT_LENGTH);
                }
                builder
                    .body(Body::from(body))
                    .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
            }
            Err(err) => {
                warn!(error = %err, url = %upstream_url, "reading upstream HTML failed");
                upstream_unreachable(wants_html)
            }
        };
    }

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

fn rewrite_set_cookie_path(raw: &str, path_prefix: &str) -> Option<String> {
    let mut changed = false;
    let parts: Vec<String> = raw
        .split(';')
        .map(|part| {
            let trimmed = part.trim();
            if let Some((k, v)) = trimmed.split_once('=')
                && k.trim().eq_ignore_ascii_case("Path")
            {
                let p = v.trim();
                if p.starts_with('/') && !p.starts_with(path_prefix) {
                    changed = true;
                    let tail = p.trim_start_matches('/');
                    return format!("Path={path_prefix}{tail}");
                }
            }
            trimmed.to_string()
        })
        .collect();
    changed.then(|| parts.join("; "))
}

fn build_upstream_ws_request(
    upstream_ws_url: &str,
    inbound_headers: &HeaderMap,
    cached: &CachedWorkspace,
    auth: &Auth,
    matched_mode: MatchedRoutingMode,
) -> anyhow::Result<tokio_tungstenite::tungstenite::http::Request<()>> {
    let mut ws_req = upstream_ws_url.into_client_request()?;
    let sanitized = sanitize_upstream_headers_for_target(
        inbound_headers,
        &cached.credentials,
        auth,
        (matched_mode == MatchedRoutingMode::Path).then_some(cached.upstream_http_base.as_str()),
    );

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
    grant: AccessGrant,
    lookup: Arc<dyn WorkspaceLookup>,
    read_only_viewer: bool,
) -> anyhow::Result<()> {
    let (upstream_ws, _) = connect_async_tls_with_config(upstream_req, None, false, None).await?;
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
            if read_only_viewer && matches!(msg, AxumWsMsg::Text(_) | AxumWsMsg::Binary(_)) {
                continue;
            }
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

    let share_monitor = async {
        let AccessGrant::Shared { ref share_id, .. } = grant else {
            return std::future::pending::<()>().await;
        };
        let mut ticker = tokio::time::interval(Duration::from_secs(10));
        ticker.tick().await;
        loop {
            ticker.tick().await;
            let now = Utc::now();
            let valid = lookup.get(workspace_id).await.is_some_and(|c| {
                c.workspace
                    .status
                    .as_ref()
                    .is_some_and(|s| s.phase == keto_core::WorkspacePhase::Ready)
                    && c.workspace
                        .spec
                        .shares
                        .iter()
                        .any(|s| s.id == *share_id && s.expires_at > now)
            });
            if !valid {
                break;
            }
        }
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
        () = share_monitor => {
            info!(workspace = workspace_id, "closing websocket after share revocation or expiry");
            let _ = client_tx
                .send(AxumWsMsg::Close(Some(AxumCloseFrame {
                    code: 1008,
                    reason: "share grant revoked or expired".into(),
                })))
                .await;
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
        AxumWsMsg::Close(frame) => TungsteniteMsg::Close(frame.map(|f| TungsteniteCloseFrame {
            code: CloseCode::from(f.code),
            reason: f.reason.as_str().into(),
        })),
    }
}

fn tungstenite_to_axum(msg: TungsteniteMsg) -> Option<AxumWsMsg> {
    match msg {
        TungsteniteMsg::Text(t) => Some(AxumWsMsg::Text(AxumUtf8Bytes::from(t.as_str()))),
        TungsteniteMsg::Binary(b) => Some(AxumWsMsg::Binary(b)),
        TungsteniteMsg::Ping(p) => Some(AxumWsMsg::Ping(p)),
        TungsteniteMsg::Pong(p) => Some(AxumWsMsg::Pong(p)),
        TungsteniteMsg::Close(frame) => Some(AxumWsMsg::Close(frame.map(|f| AxumCloseFrame {
            code: u16::from(f.code),
            reason: AxumUtf8Bytes::from(f.reason.as_str()),
        }))),
        TungsteniteMsg::Frame(_) => None,
    }
}

/// Strips hop-by-hop headers, `Authorization`, identity headers, Kronos auth cookies and share
/// credentials, merges multiple `Cookie` headers (HTTP/2), and injects only the per-session
/// upstream credential.
#[must_use]
pub fn sanitize_upstream_headers(
    inbound: &HeaderMap,
    credentials: &UpstreamCredentials,
    auth: &Auth,
) -> HeaderMap {
    sanitize_upstream_headers_for_target(inbound, credentials, auth, None)
}

fn sanitize_upstream_headers_for_target(
    inbound: &HeaderMap,
    credentials: &UpstreamCredentials,
    auth: &Auth,
    rewrite_origin: Option<&str>,
) -> HeaderMap {
    let mut out = HeaderMap::new();
    let identity_headers = auth.identity_headers();
    let mut merged_cookies: Vec<String> = Vec::new();

    for (name, value) in inbound {
        let lower = name.as_str().to_ascii_lowercase();
        if HOP_BY_HOP_HEADERS.contains(&lower.as_str())
            || lower == "host"
            || lower == "authorization"
            || lower == "x-keto-share"
            || lower.starts_with("x-authentik-")
            || lower.starts_with("sec-websocket-")
            || identity_headers.contains(&lower)
        {
            continue;
        }

        if lower == "origin" && rewrite_origin.is_some() {
            continue;
        }

        if lower == "cookie" {
            if let Ok(raw) = value.to_str() {
                for pair in raw.split(';').map(str::trim) {
                    let key = pair.split('=').next().unwrap_or("").trim();
                    if !key.is_empty()
                        && !auth.is_auth_cookie(key)
                        && !key.starts_with("keto_share_")
                    {
                        merged_cookies.push(pair.to_string());
                    }
                }
            }
            continue;
        }

        out.append(name.clone(), value.clone());
    }

    if !merged_cookies.is_empty()
        && let Ok(val) = HeaderValue::from_str(&merged_cookies.join("; "))
    {
        out.insert(header::COOKIE, val);
    }

    if let Some(origin) = rewrite_origin
        && let Ok(val) = HeaderValue::from_str(origin)
    {
        out.insert(header::ORIGIN, val);
    }

    if let UpstreamCredentials::Basic { username, password } = credentials {
        let encoded = BASE64_STANDARD.encode(format!("{username}:{password}"));
        if let Ok(val) = HeaderValue::from_str(&format!("Basic {encoded}")) {
            out.insert(header::AUTHORIZATION, val);
        }
    }

    out
}

fn authz_error_response(err: &AuthzError, headers: &HeaderMap) -> Response {
    let wants_html = headers
        .get(header::ACCEPT)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.contains("text/html"));

    if wants_html && let AuthzError::WorkspaceNotReady(ws, phase) = err {
        let escaped_ws = escape_html(ws);
        let html = format!(
            "<!doctype html><html><head><meta charset=\"utf-8\"><meta http-equiv=\"refresh\" content=\"3\"><title>Starting {escaped_ws}</title></head><body style=\"font-family:system-ui,sans-serif;background:#0f172a;color:#e2e8f0;display:grid;place-items:center;min-height:100vh;margin:0\"><div style=\"text-align:center;max-width:440px;padding:2rem\"><h1>Workspace is starting</h1><p><code>{escaped_ws}</code> is currently <strong>{phase:?}</strong>. This page refreshes automatically.</p></div></body></html>"
        );
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            [(header::CONTENT_TYPE, "text/html; charset=utf-8")],
            html,
        )
            .into_response();
    }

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

fn escape_html(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#x27;"),
            _ => out.push(ch),
        }
    }
    out
}

#[cfg(test)]
mod inject_tests {
    use super::{STREAM_PAGE_STYLE, inject_head_style};

    #[test]
    fn style_goes_right_after_head() {
        let html =
            "<!doctype html><html><HEAD lang=\"en\"><title>x</title></head><body></body></html>";
        let out = inject_head_style(html, STREAM_PAGE_STYLE);
        assert!(out.starts_with(&format!(
            "<!doctype html><html><HEAD lang=\"en\">{STREAM_PAGE_STYLE}<title>"
        )));
    }

    #[test]
    fn page_without_head_gets_style_first() {
        assert_eq!(
            inject_head_style("<p>hi</p>", "<style></style>"),
            "<style></style><p>hi</p>"
        );
    }
}
