pub mod admin;
pub mod shares;
pub mod user;

use std::net::SocketAddr;
use std::sync::Arc;

use axum::extract::{FromRef, State};
use axum::http::{HeaderValue, Method, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post, put};
use axum::{Json, Router};
use chrono::{DateTime, Duration, Utc};
use dashmap::DashMap;
use keto_auth::{Authenticator, Principal};
use keto_crds::{ShareRole, Workspace, WorkspacePhase, WorkspaceTemplate, parse_duration};
use metrics_exporter_prometheus::PrometheusHandle;
use serde::Serialize;
use tokio::sync::watch;
use tower_http::cors::{Any, CorsLayer};
use tower_http::trace::TraceLayer;
use tracing::{info, warn};
use uuid::Uuid;

use crate::config::ServerConfig;
use crate::quota::QuotaError;
use crate::selkies::SelkiesTokenClient;
use crate::store::{ControlPlaneStore, StoreError};

/// Cached per-workspace owner token used when `selkies.tokenMode` is enabled.
#[derive(Debug, Clone)]
pub struct OwnerTokenEntry {
    pub token: String,
    pub expires_at: DateTime<Utc>,
    pub last_sync_fingerprint: Option<String>,
}

/// Shared Axum state for `keto-server`.
#[derive(Clone)]
pub struct ServerState {
    pub config: ServerConfig,
    pub authenticator: Authenticator,
    pub store: Arc<dyn ControlPlaneStore>,
    pub selkies: SelkiesTokenClient,
    pub metrics_handle: Option<PrometheusHandle>,
    pub owner_tokens: Arc<DashMap<String, OwnerTokenEntry>>,
}

impl ServerState {
    /// Creates a new [`ServerState`] with a fresh owner-token cache.
    #[must_use]
    pub fn new(
        config: ServerConfig,
        authenticator: Authenticator,
        store: Arc<dyn ControlPlaneStore>,
        selkies: SelkiesTokenClient,
        metrics_handle: Option<PrometheusHandle>,
    ) -> Self {
        Self {
            config,
            authenticator,
            store,
            selkies,
            metrics_handle,
            owner_tokens: Arc::new(DashMap::new()),
        }
    }
}

impl FromRef<ServerState> for Authenticator {
    fn from_ref(state: &ServerState) -> Self {
        state.authenticator.clone()
    }
}

/// Structured HTTP error responses across `keto-server` API endpoints.
#[derive(Debug)]
pub enum ApiError {
    Forbidden(String),
    NotFound(String),
    BadRequest(String),
    Conflict(String),
    QuotaExceeded(String),
    Internal(String),
}

#[derive(Serialize)]
struct ErrorPayload<'a> {
    error: &'a str,
    message: &'a str,
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let (status, code, message) = match &self {
            Self::Forbidden(m) => (StatusCode::FORBIDDEN, "forbidden", m.as_str()),
            Self::NotFound(m) => (StatusCode::NOT_FOUND, "not_found", m.as_str()),
            Self::BadRequest(m) => (StatusCode::BAD_REQUEST, "bad_request", m.as_str()),
            Self::Conflict(m) => (StatusCode::CONFLICT, "conflict", m.as_str()),
            Self::QuotaExceeded(m) => (StatusCode::TOO_MANY_REQUESTS, "quota_exceeded", m.as_str()),
            Self::Internal(m) => (
                StatusCode::INTERNAL_SERVER_ERROR,
                "internal_error",
                m.as_str(),
            ),
        };
        (
            status,
            Json(ErrorPayload {
                error: code,
                message,
            }),
        )
            .into_response()
    }
}

impl From<StoreError> for ApiError {
    fn from(err: StoreError) -> Self {
        match err {
            StoreError::NotFound(m) => Self::NotFound(m),
            StoreError::AlreadyExists(m) => Self::Conflict(m),
            StoreError::Kube(kube::Error::Api(ae)) if ae.code == 409 => Self::Conflict(ae.message),
            StoreError::Kube(kube::Error::Api(ae)) if ae.code == 404 => Self::NotFound(ae.message),
            other => Self::Internal(other.to_string()),
        }
    }
}

impl From<QuotaError> for ApiError {
    fn from(err: QuotaError) -> Self {
        match err {
            QuotaError::Exceeded { message, .. } => Self::QuotaExceeded(message),
        }
    }
}

/// Builds the complete `keto-server` Axum router.
pub fn build_router(state: ServerState) -> Router {
    let cors = build_cors_layer(&state.config.cors_origins);

    let api_routes = Router::new()
        .route("/me", get(user::get_me))
        .route("/templates", get(user::list_templates))
        .route(
            "/workspaces",
            get(user::list_workspaces).post(user::create_workspace),
        )
        .route(
            "/workspaces/{id}",
            get(user::get_workspace).delete(user::delete_workspace),
        )
        .route("/workspaces/{id}/stop", post(user::stop_workspace))
        .route("/workspaces/{id}/extend", post(user::extend_workspace))
        .route(
            "/workspaces/{id}/reset-pvc",
            post(user::reset_workspace_pvc),
        )
        .route("/workspaces/{id}/events", get(user::workspace_events))
        .route(
            "/workspaces/{id}/shares",
            get(shares::list_shares).post(shares::create_share),
        )
        .route(
            "/workspaces/{id}/shares/{share_id}",
            delete(shares::revoke_share),
        )
        .route("/admin/workspaces", get(admin::list_all_workspaces))
        .route(
            "/admin/workspaces/{id}/force-stop",
            post(admin::force_stop_workspace),
        )
        .route("/admin/capacity", get(admin::get_cluster_capacity))
        .route(
            "/admin/crds/{kind}",
            get(admin::list_crds).post(admin::create_crd),
        )
        .route(
            "/admin/crds/{kind}/{name}",
            put(admin::update_crd).delete(admin::delete_crd),
        );

    let oidc_router = state.authenticator.oidc_router();

    let mut router = Router::new()
        .route(
            "/healthz",
            get(|| async { (StatusCode::OK, Json(serde_json::json!({ "status": "ok" }))) }),
        )
        .route(
            "/readyz",
            get(|| async {
                (
                    StatusCode::OK,
                    Json(serde_json::json!({ "status": "ready" })),
                )
            }),
        )
        .route("/metrics", get(metrics_handler))
        .nest("/api/v1", api_routes)
        .with_state(state);

    if let Some(oidc) = oidc_router {
        router = router.merge(oidc);
    }

    router.layer(TraceLayer::new_for_http()).layer(cors)
}

async fn metrics_handler(State(state): State<ServerState>) -> Response {
    match &state.metrics_handle {
        Some(handle) => handle.render().into_response(),
        None => (StatusCode::NOT_FOUND, "metrics exporter disabled").into_response(),
    }
}

fn build_cors_layer(origins: &[String]) -> CorsLayer {
    let base = CorsLayer::new()
        .allow_methods([
            Method::GET,
            Method::POST,
            Method::PUT,
            Method::DELETE,
            Method::OPTIONS,
        ])
        .allow_headers(Any);

    if origins.is_empty() {
        return base;
    }

    let parsed: Vec<HeaderValue> = origins
        .iter()
        .filter_map(|o| HeaderValue::from_str(o).ok())
        .collect();
    if parsed.is_empty() {
        base
    } else {
        base.allow_origin(parsed).allow_credentials(true)
    }
}

/// Runs the control-plane REST and SSE server until `shutdown` signals termination.
pub async fn run_server(
    state: ServerState,
    mut shutdown: watch::Receiver<bool>,
) -> anyhow::Result<()> {
    let bind: SocketAddr = state.config.bind_addr.parse()?;
    let app = build_router(state);
    let listener = tokio::net::TcpListener::bind(bind).await?;
    info!(%bind, "keto-server control plane listening");
    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(async move {
        while !*shutdown.borrow() {
            if shutdown.changed().await.is_err() {
                break;
            }
        }
    })
    .await?;
    Ok(())
}

pub(crate) fn is_workspace_owner(principal: &Principal, ws: &Workspace) -> bool {
    ws.spec.owner.uid == principal.uid || ws.spec.owner.username == principal.username
}

/// Ensures an owner Selkies token exists (and is synced with the Pod when Ready) for `tokenMode: true`.
pub(crate) async fn ensure_owner_selkies_token(
    state: &ServerState,
    ws: &Workspace,
    tpl: Option<&WorkspaceTemplate>,
    force_sync: bool,
) -> Option<String> {
    let tpl = tpl?;
    if !tpl.spec.selkies.token_mode {
        return None;
    }
    let ws_name = ws.metadata.name.as_deref()?;
    let now = Utc::now();

    let (token, prev_fp) = {
        let mut entry = state
            .owner_tokens
            .entry(ws_name.to_string())
            .or_insert_with(|| OwnerTokenEntry {
                token: format!("own-{}", &Uuid::new_v4().simple().to_string()[..12]),
                expires_at: now + Duration::hours(12),
                last_sync_fingerprint: None,
            });
        if entry.expires_at <= now {
            entry.token = format!("own-{}", &Uuid::new_v4().simple().to_string()[..12]);
            entry.expires_at = now + Duration::hours(12);
            entry.last_sync_fingerprint = None;
        }
        (entry.token.clone(), entry.last_sync_fingerprint.clone())
    };

    if let Some(status) = ws.status.as_ref()
        && status.phase == WorkspacePhase::Ready
        && let (Some(secret_name), Some(svc_name)) = (
            status.secret_name.as_deref(),
            status.service_name.as_deref(),
        )
    {
        let share_ids: Vec<&str> = ws.spec.shares.iter().map(|s| s.id.as_str()).collect();
        let fp = format!("{}:{}:{}", secret_name, svc_name, share_ids.join(","));
        if (force_sync || prev_fp.as_deref() != Some(fp.as_str()))
            && let Ok(Some(master_token)) = state.store.get_selkies_master_token(secret_name).await
        {
            let port = tpl.spec.selkies.port;
            let base_url = format!(
                "http://{svc_name}.{}.svc.cluster.local:{port}",
                state.config.workspaces_namespace
            );
            match state
                .selkies
                .sync_tokens(&base_url, &master_token, Some(&token), &ws.spec.shares)
                .await
            {
                Ok(()) => {
                    if let Some(mut entry) = state.owner_tokens.get_mut(ws_name) {
                        entry.last_sync_fingerprint = Some(fp);
                    }
                }
                Err(err) => {
                    warn!(workspace = ws_name, error = %err, "failed to sync Selkies tokens");
                }
            }
        }
    }

    Some(token)
}

pub(crate) fn compute_workspace_dto(
    config: &ServerConfig,
    ws: &Workspace,
    tpl: Option<&WorkspaceTemplate>,
    share_token: Option<&str>,
    role: Option<ShareRole>,
    owner_selkies_token: Option<&str>,
) -> user::WorkspaceDto {
    let name = ws.metadata.name.clone().unwrap_or_default();
    let namespace = ws
        .metadata
        .namespace
        .clone()
        .unwrap_or_else(|| config.system_namespace.clone());
    let token_mode = tpl.is_some_and(|t| t.spec.selkies.token_mode);
    let selkies_token = if token_mode {
        share_token.or(owner_selkies_token)
    } else {
        None
    };
    let viewer_fallback = !token_mode && role == Some(ShareRole::Viewer);

    let stream_url = config.build_stream_url(&name, share_token, selkies_token, viewer_fallback);
    let reset_allowed =
        !ws.spec.ephemeral && tpl.is_some_and(|t| t.spec.persistence.allow_user_reset);
    let idle_warning_before_secs = tpl
        .and_then(|t| parse_duration(&t.spec.lifecycle.idle_warning_before).ok())
        .map_or(300, |d| d.num_seconds().max(0));

    user::WorkspaceDto {
        name,
        namespace,
        spec: ws.spec.clone(),
        status: ws.status.clone().unwrap_or_default(),
        template: tpl.map(|t| user::TemplateSummaryDto {
            name: t.metadata.name.clone().unwrap_or_default(),
            display_name: t.spec.display_name.clone(),
            icon: t.spec.icon.clone(),
            category: t.spec.category.clone(),
            multi_monitor: t.spec.selkies.multi_monitor,
            webrtc_enabled: t.spec.selkies.webrtc_enabled,
            token_mode: t.spec.selkies.token_mode,
        }),
        stream_url,
        reset_allowed,
        idle_warning_before_secs,
        share_role: role,
    }
}
