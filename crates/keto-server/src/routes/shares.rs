use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use chrono::{Duration, Utc};
use keto_core::{ShareGrant, ShareRole};
use kronos_auth::Principal;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::routes::invites::require_account;
use crate::routes::user::require_owned_workspace;
use crate::routes::{ServerState, sync_workspace_tokens};
use kronos_http::ApiError;

fn require_share_access(principal: &Principal, perm: &str) -> Result<(), ApiError> {
    require_account(principal)?;
    if principal.is_admin() || principal.has_any_permission(&["workspaces.manage", perm]) {
        return Ok(());
    }
    Err(ApiError::forbidden(format!(
        "Missing required permission: {perm}"
    )))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ShareDto {
    pub grant: ShareGrant,
    pub portal_url: String,
    pub stream_url: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateShareRequest {
    pub role: ShareRole,
    #[serde(default = "default_expires_minutes")]
    pub expires_in_minutes: i64,
    #[serde(default)]
    pub allowed_users: Vec<String>,
}

fn default_expires_minutes() -> i64 {
    120
}

#[derive(Serialize)]
pub struct Person {
    pub username: String,
    pub name: String,
}

/// `GET /api/v1/workspaces/:id/shares/people` – Who a share can be limited to: everyone who may
/// open Keto. Empty without a directory.
pub async fn list_people(
    State(state): State<ServerState>,
    principal: Principal,
    Path(id): Path<String>,
) -> Result<Json<Vec<Person>>, ApiError> {
    require_share_access(&principal, "workspaces.launch")?;
    require_owned_workspace(&state, &principal, &id).await?;
    let directory = match state.rbac.directory() {
        Some(directory) => directory.get().await,
        None => None,
    };
    Ok(Json(directory.map_or_else(Vec::new, |d| {
        d.users
            .iter()
            .filter(|u| u.access && u.username != principal.username)
            .map(|u| Person {
                username: u.username.clone(),
                name: u.name.clone(),
            })
            .collect()
    })))
}

/// `GET /api/v1/workspaces/:id/shares` – Lists share grants for an owned workspace.
pub async fn list_shares(
    State(state): State<ServerState>,
    principal: Principal,
    Path(id): Path<String>,
) -> Result<Json<Vec<ShareDto>>, ApiError> {
    require_share_access(&principal, "workspaces.read")?;
    let ws = require_owned_workspace(&state, &principal, &id).await?;
    let tpl = state.store.get_template(&ws.spec.template_ref).await?;
    let token_mode = tpl.is_some_and(|t| t.spec.selkies.token_mode);

    let shares = ws
        .spec
        .shares
        .into_iter()
        .map(|grant| {
            let selkies_token = if token_mode {
                Some(grant.id.as_str())
            } else {
                None
            };
            let viewer_fallback = !token_mode && grant.role == ShareRole::Viewer;
            let stream_url = state.config.streams.stream_url(
                &id,
                Some(&grant.id),
                selkies_token,
                viewer_fallback,
            );
            let portal_url = state.config.portal_share_url(&id, &grant.id);
            ShareDto {
                grant,
                portal_url,
                stream_url,
            }
        })
        .collect();

    Ok(Json(shares))
}

/// `POST /api/v1/workspaces/:id/shares` – Creates a time-limited `Viewer` or `Controller` share link.
pub async fn create_share(
    State(state): State<ServerState>,
    principal: Principal,
    Path(id): Path<String>,
    Json(req): Json<CreateShareRequest>,
) -> Result<(StatusCode, Json<ShareDto>), ApiError> {
    require_share_access(&principal, "workspaces.launch")?;
    if req.expires_in_minutes <= 0 || req.expires_in_minutes > 60 * 24 * 7 {
        return Err(ApiError::bad_request(
            "expiresInMinutes must be between 1 and 10080 (7 days)".to_string(),
        ));
    }

    let ws = require_owned_workspace(&state, &principal, &id).await?;
    let tpl = state.store.get_template(&ws.spec.template_ref).await?;
    let token_mode = tpl.as_ref().is_some_and(|t| t.spec.selkies.token_mode);
    if !token_mode && req.role == ShareRole::Viewer {
        return Err(ApiError::bad_request(
            "Viewer role requires selkies.tokenMode=true on this template".to_string(),
        ));
    }

    let now = Utc::now();
    let short = &Uuid::new_v4().simple().to_string()[..10];
    let share_id = format!("shr-{short}");

    let grant = ShareGrant {
        id: share_id.clone(),
        role: req.role,
        created_by: principal.username.clone(),
        created_at: Some(now),
        expires_at: now + Duration::minutes(req.expires_in_minutes),
        allowed_users: req.allowed_users,
    };

    let mut shares = ws.spec.shares;
    shares.retain(|s| s.expires_at > now);
    shares.push(grant.clone());

    let updated = state.store.set_shares(&id, shares).await?;

    if token_mode {
        sync_workspace_tokens(&state, &updated, tpl.as_ref(), true).await?;
    }

    let selkies_token = if token_mode {
        Some(share_id.as_str())
    } else {
        None
    };
    let viewer_fallback = !token_mode && grant.role == ShareRole::Viewer;
    let stream_url =
        state
            .config
            .streams
            .stream_url(&id, Some(&share_id), selkies_token, viewer_fallback);
    let portal_url = state.config.portal_share_url(&id, &share_id);

    Ok((
        StatusCode::CREATED,
        Json(ShareDto {
            grant,
            portal_url,
            stream_url,
        }),
    ))
}

/// `DELETE /api/v1/workspaces/:id/shares/:share_id` – Immediately revokes an existing share grant.
pub async fn revoke_share(
    State(state): State<ServerState>,
    principal: Principal,
    Path((id, share_id)): Path<(String, String)>,
) -> Result<StatusCode, ApiError> {
    require_share_access(&principal, "workspaces.launch")?;
    let ws = require_owned_workspace(&state, &principal, &id).await?;
    let before = ws.spec.shares.len();
    let shares: Vec<ShareGrant> = ws
        .spec
        .shares
        .into_iter()
        .filter(|s| s.id != share_id)
        .collect();
    if shares.len() == before {
        return Err(ApiError::not_found(format!(
            "Share '{share_id}' not found on workspace '{id}'"
        )));
    }

    let updated = state.store.set_shares(&id, shares).await?;
    let tpl = state.store.get_template(&updated.spec.template_ref).await?;
    if tpl.as_ref().is_some_and(|t| t.spec.selkies.token_mode) {
        sync_workspace_tokens(&state, &updated, tpl.as_ref(), true).await?;
    }

    Ok(StatusCode::NO_CONTENT)
}
