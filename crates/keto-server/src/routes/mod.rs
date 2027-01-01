pub mod admin;
pub mod invites;
pub mod shares;
pub mod tokens;
pub mod user;

use std::sync::Arc;

use axum::Router;
use axum::http::StatusCode;
use axum::routing::{delete, get, post};
use chrono::{DateTime, Duration, Utc};
use dashmap::DashMap;
use keto_core::{Config, ShareRole, Workspace, WorkspacePhase, WorkspaceTemplate, parse_duration};
use kronos_auth::{Auth, Principal};
use kronos_http::ApiError;
use tracing::warn;
use uuid::Uuid;

use crate::invite_store::{InMemoryInviteStore, InviteStore};
use crate::preferences::PreferencesStore;
use crate::quota::QuotaError;
use crate::selkies::SelkiesTokenClient;
use crate::store::{ControlPlaneStore, StoreError};
use crate::template_access::TemplateAccessStore;
use crate::token_store::ApiTokenStore;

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
    pub config: Arc<Config>,
    pub store: Arc<dyn ControlPlaneStore>,
    pub selkies: SelkiesTokenClient,
    pub rbac: kronos_rbac::RbacService,
    pub tokens: Arc<dyn ApiTokenStore>,
    pub template_access: Arc<dyn TemplateAccessStore>,
    pub preferences: Arc<dyn PreferencesStore>,
    pub invites: Arc<dyn InviteStore>,
    /// Signs guests in; without it nobody can join.
    pub auth: Option<Auth>,
    pub owner_tokens: Arc<DashMap<String, OwnerTokenEntry>>,
    pub user_launch_locks: Arc<DashMap<String, Arc<tokio::sync::Mutex<()>>>>,
}

impl ServerState {
    /// Creates a new [`ServerState`] with a fresh owner-token cache.
    #[must_use]
    pub fn new(
        config: Arc<Config>,
        store: Arc<dyn ControlPlaneStore>,
        selkies: SelkiesTokenClient,
        rbac: kronos_rbac::RbacService,
        tokens: Arc<dyn ApiTokenStore>,
        template_access: Arc<dyn TemplateAccessStore>,
        preferences: Arc<dyn PreferencesStore>,
    ) -> Self {
        Self {
            config,
            store,
            selkies,
            rbac,
            tokens,
            template_access,
            preferences,
            invites: Arc::new(InMemoryInviteStore::default()),
            auth: None,
            owner_tokens: Arc::new(DashMap::new()),
            user_launch_locks: Arc::new(DashMap::new()),
        }
    }

    /// Lets guests in with the invitations of `invites`; `auth` gives them their session.
    #[must_use]
    pub fn with_guests(mut self, invites: Arc<dyn InviteStore>, auth: Auth) -> Self {
        self.invites = invites;
        self.auth = Some(auth);
        self
    }

    /// One start at a time per person, or per invitation.
    pub(crate) fn launch_lock(&self, key: &str) -> Arc<tokio::sync::Mutex<()>> {
        if self.user_launch_locks.len() > 4096 {
            self.user_launch_locks
                .retain(|_, v| Arc::strong_count(v) > 1);
        }
        self.user_launch_locks
            .entry(key.to_string())
            .or_default()
            .clone()
    }
}

impl From<StoreError> for ApiError {
    fn from(err: StoreError) -> Self {
        match err {
            StoreError::NotFound(m) => Self::not_found(m),
            StoreError::AlreadyExists(m) => Self::conflict(m),
            StoreError::Kube(kube::Error::Api(ae)) if ae.code == 409 => Self::conflict(ae.message),
            StoreError::Kube(kube::Error::Api(ae)) if ae.code == 404 => Self::not_found(ae.message),
            other => Self::internal(other),
        }
    }
}

impl From<QuotaError> for ApiError {
    fn from(err: QuotaError) -> Self {
        match err {
            QuotaError::Exceeded { message, .. } => {
                Self::new(StatusCode::TOO_MANY_REQUESTS, "quota_exceeded").detail(message)
            }
        }
    }
}

/// The `/api/v1` router (wrap with `Auth::install` and serve with `kronos_http::Server`).
pub fn router(state: ServerState) -> Router {
    let rbac_service = state.rbac.clone();
    let api_routes = Router::new()
        .route("/openapi.json", get(crate::openapi::get_openapi))
        .route(
            "/tokens",
            get(tokens::list_tokens).post(tokens::create_token),
        )
        .route("/tokens/{id}", delete(tokens::revoke_token))
        .route("/quota", get(user::get_quota))
        .route(
            "/preferences",
            get(user::get_preferences).put(user::put_preferences),
        )
        .route("/templates", get(user::list_templates))
        .route("/templates/{name}", get(user::get_template))
        .route(
            "/workspaces",
            get(user::list_workspaces).post(user::create_workspace),
        )
        .route(
            "/workspaces/{id}",
            get(user::get_workspace).delete(user::delete_workspace),
        )
        .route("/workspaces/{id}/start", post(user::start_workspace))
        .route("/workspaces/{id}/stop", post(user::stop_workspace))
        .route("/workspaces/{id}/restart", post(user::restart_workspace))
        .route("/workspaces/{id}/extend", post(user::extend_workspace))
        .route(
            "/workspaces/{id}/reset-pvc",
            post(user::reset_workspace_pvc),
        )
        .route("/workspaces/{id}/logs", get(user::get_workspace_logs))
        .route("/workspaces/{id}/events", get(user::workspace_events))
        .route(
            "/workspaces/{id}/shares",
            get(shares::list_shares).post(shares::create_share),
        )
        .route("/workspaces/{id}/shares/people", get(shares::list_people))
        .route(
            "/workspaces/{id}/shares/{share_id}",
            delete(shares::revoke_share),
        )
        .route(
            "/invites",
            get(invites::list_invites).post(invites::create_invite),
        )
        .route(
            "/invites/{id}",
            get(invites::get_invitation).delete(invites::delete_invite),
        )
        .route("/invites/{id}/join", post(invites::join_invite))
        .route("/admin/workspaces", get(admin::list_all_workspaces))
        .route(
            "/admin/workspaces/{id}",
            delete(admin::delete_any_workspace),
        )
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
            get(admin::get_crd)
                .put(admin::update_crd)
                .delete(admin::delete_crd),
        )
        .route(
            "/admin/template-access",
            get(admin::get_template_access).put(admin::put_template_access),
        );

    Router::new()
        .nest("/api/v1", api_routes)
        .with_state(state)
        .merge(kronos_rbac::router(rbac_service))
}

pub(crate) fn is_workspace_owner(principal: &Principal, ws: &Workspace) -> bool {
    ws.spec.owner.is(&principal.subject, &principal.username)
}

/// Deterministically derives an owner Selkies token from the workspace's master token and name
/// so all `keto-server` replicas agree on the same `own-` token without cross-replica state.
fn derive_owner_token(master_token: &str, ws_name: &str) -> String {
    let hash = kronos_auth::hash_api_token(&format!("{master_token}:{ws_name}"));
    format!("own-{}", &hash[..32])
}

/// Ensures an owner Selkies token exists (and is synced with the Pod when Ready) for `tokenMode: true`.
pub(crate) async fn ensure_owner_selkies_token(
    state: &ServerState,
    ws: &Workspace,
    tpl: Option<&WorkspaceTemplate>,
    force_sync: bool,
) -> Option<String> {
    match sync_workspace_tokens_inner(state, ws, tpl, force_sync).await {
        Ok(tok) => tok,
        Err(boxed) => Some(boxed.0),
    }
}

/// Ensures an owner Selkies token exists and propagates Selkies sync failures for `Ready` pods.
pub(crate) async fn sync_workspace_tokens(
    state: &ServerState,
    ws: &Workspace,
    tpl: Option<&WorkspaceTemplate>,
    force_sync: bool,
) -> Result<Option<String>, ApiError> {
    sync_workspace_tokens_inner(state, ws, tpl, force_sync)
        .await
        .map_err(|boxed| boxed.1)
}

async fn sync_workspace_tokens_inner(
    state: &ServerState,
    ws: &Workspace,
    tpl: Option<&WorkspaceTemplate>,
    force_sync: bool,
) -> Result<Option<String>, Box<(String, ApiError)>> {
    let Some(tpl) = tpl else {
        return Ok(None);
    };
    if !tpl.spec.selkies.token_mode {
        return Ok(None);
    }
    let Some(ws_name) = ws.metadata.name.as_deref() else {
        return Ok(None);
    };
    let now = Utc::now();

    if state.owner_tokens.len() > 2048 {
        state.owner_tokens.retain(|_, v| v.expires_at > now);
    }

    let secret_name = ws.status.as_ref().and_then(|s| s.secret_name.as_deref());
    let master_token = match secret_name {
        Some(name) => state
            .store
            .get_selkies_master_token(name)
            .await
            .ok()
            .flatten(),
        None => None,
    };

    let (token, prev_fp) = {
        let derived = master_token
            .as_deref()
            .map(|mt| derive_owner_token(mt, ws_name));
        let mut entry = state
            .owner_tokens
            .entry(ws_name.to_string())
            .or_insert_with(|| OwnerTokenEntry {
                token: derived.clone().unwrap_or_else(|| {
                    format!("own-{}", &Uuid::new_v4().simple().to_string()[..12])
                }),
                expires_at: now + Duration::hours(12),
                last_sync_fingerprint: None,
            });
        if let Some(ref deterministic) = derived {
            if entry.token != *deterministic {
                entry.token.clone_from(deterministic);
                entry.last_sync_fingerprint = None;
            }
            entry.expires_at = now + Duration::hours(12);
        } else if entry.expires_at <= now {
            entry.token = format!("own-{}", &Uuid::new_v4().simple().to_string()[..12]);
            entry.expires_at = now + Duration::hours(12);
            entry.last_sync_fingerprint = None;
        }
        (entry.token.clone(), entry.last_sync_fingerprint.clone())
    };

    if let Some(status) = ws.status.as_ref()
        && status.phase == WorkspacePhase::Ready
        && let (Some(secret_name), Some(svc_name), Some(master_token)) = (
            secret_name,
            status.service_name.as_deref(),
            master_token.as_deref(),
        )
    {
        let share_ids: Vec<&str> = ws.spec.shares.iter().map(|s| s.id.as_str()).collect();
        let fp = format!("{}:{}:{}", secret_name, svc_name, share_ids.join(","));
        if force_sync || prev_fp.as_deref() != Some(fp.as_str()) {
            let port = tpl.spec.selkies.port;
            let base_url = format!(
                "http://{svc_name}.{}.svc.cluster.local:{port}",
                state.config.kubernetes.workspaces_namespace
            );
            match state
                .selkies
                .sync_tokens(&base_url, master_token, Some(&token), &ws.spec.shares)
                .await
            {
                Ok(()) => {
                    if let Some(mut entry) = state.owner_tokens.get_mut(ws_name) {
                        entry.last_sync_fingerprint = Some(fp);
                    }
                }
                Err(err) => {
                    warn!(workspace = ws_name, error = %err, "failed to sync Selkies tokens");
                    return Err(Box::new((
                        token,
                        ApiError::bad_gateway(format!("failed to sync Selkies tokens: {err}")),
                    )));
                }
            }
        }
    }

    Ok(Some(token))
}

pub(crate) fn compute_workspace_dto(
    config: &Config,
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
        .unwrap_or_else(|| config.kubernetes.system_namespace.clone());
    let token_mode = tpl.is_some_and(|t| t.spec.selkies.token_mode);
    let selkies_token = if token_mode {
        share_token.or(owner_selkies_token)
    } else {
        None
    };
    let viewer_fallback = !token_mode && role == Some(ShareRole::Viewer);

    let stream_url = config
        .streams
        .stream_url(&name, share_token, selkies_token, viewer_fallback);
    let reset_allowed =
        !ws.spec.ephemeral && tpl.is_some_and(|t| t.spec.persistence.allow_user_reset);
    let idle_warning_before_secs = tpl
        .and_then(|t| parse_duration(&t.spec.lifecycle.idle_warning_before).ok())
        .map_or(300, |d| d.num_seconds().max(0));

    // The id of a share is what opens it. Owners read theirs from the shares endpoint; a guest
    // would find the id of a share with more rights here.
    let mut spec = ws.spec.clone();
    spec.shares.clear();

    user::WorkspaceDto {
        name,
        namespace,
        spec,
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
        share_id: share_token.map(ToString::to_string),
        share_role: role,
    }
}
