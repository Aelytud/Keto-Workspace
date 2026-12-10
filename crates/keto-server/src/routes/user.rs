use std::collections::BTreeMap;
use std::convert::Infallible;
use std::time::Duration;

use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::sse::{Event, KeepAlive, Sse};
use chrono::Utc;
use futures::{Stream, StreamExt};
use k8s_openapi::apimachinery::pkg::apis::meta::v1::ObjectMeta;
use keto_core::{
    DesiredState, GitOpsInfo, LABEL_OWNER, LABEL_TEMPLATE, PersistenceMode, ShareRole, Workspace,
    WorkspaceOwner, WorkspacePhase, WorkspaceSpec, WorkspaceStatus, WorkspaceTemplate,
    WorkspaceTemplateSpec, detect_gitops_manager, parse_duration, sanitize_k8s_name,
};
use kronos_auth::Principal;
use serde::{Deserialize, Serialize};
use tokio_stream::wrappers::BroadcastStream;
use uuid::Uuid;

use crate::capacity::{
    TemplateAvailability, compute_cluster_capacity, compute_template_availability,
};
use crate::quota::{
    QuotaSummary, check_launch_quota, evaluate_quota_usage, resolve_effective_quota,
};
use crate::routes::{
    ServerState, compute_workspace_dto, ensure_owner_selkies_token, is_workspace_owner,
};
use kronos_http::ApiError;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QuotaResponse {
    pub quota: QuotaSummary,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogTemplateDto {
    pub name: String,
    pub namespace: String,
    pub spec: WorkspaceTemplateSpec,
    pub availability: TemplateAvailability,
    pub gitops: GitOpsInfo,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TemplateSummaryDto {
    pub name: String,
    pub display_name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    pub category: String,
    pub multi_monitor: bool,
    pub webrtc_enabled: bool,
    pub token_mode: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceDto {
    pub name: String,
    pub namespace: String,
    pub spec: WorkspaceSpec,
    pub status: WorkspaceStatus,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub template: Option<TemplateSummaryDto>,
    pub stream_url: String,
    pub reset_allowed: bool,
    pub idle_warning_before_secs: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub share_role: Option<ShareRole>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateWorkspaceRequest {
    pub template_ref: String,
}

#[derive(Deserialize)]
pub struct ShareQuery {
    pub share: Option<String>,
}

/// `GET /api/v1/me` – Returns authenticated user identity, auth mode, and current quota usage.
/// `GET /api/v1/quota` – Effective quota and current usage of the signed-in user.
pub async fn get_quota(
    State(state): State<ServerState>,
    principal: Principal,
) -> Result<Json<QuotaResponse>, ApiError> {
    let quotas = state.store.list_quotas().await?;
    let workspaces = state.store.list_workspaces().await?;
    let templates: BTreeMap<String, WorkspaceTemplate> = state
        .store
        .list_templates()
        .await?
        .into_iter()
        .filter_map(|t| t.metadata.name.clone().map(|n| (n, t)))
        .collect();

    let effective = resolve_effective_quota(&principal, &quotas);
    let usage = evaluate_quota_usage(&principal, &workspaces, &templates);

    Ok(Json(QuotaResponse {
        quota: QuotaSummary { effective, usage },
    }))
}

/// `GET /api/v1/templates` – Returns authorized templates with live cluster/GPU availability.
pub async fn list_templates(
    State(state): State<ServerState>,
    principal: Principal,
) -> Result<Json<Vec<CatalogTemplateDto>>, ApiError> {
    let can_manage = principal.is_admin()
        || principal.has_any_permission(&["templates.manage", "workspaces.manage"]);
    if !can_manage {
        principal
            .require_permission("templates.read")
            .map_err(|e| ApiError::forbidden(e.to_string()))?;
    }
    let mut templates = state.store.list_templates().await?;
    templates.retain(|t| {
        t.spec.allows_principal_with_manage(
            &principal.subject,
            &principal.username,
            &principal.groups,
            can_manage,
        )
    });
    templates.sort_by(|a, b| {
        a.spec
            .sort_order
            .cmp(&b.spec.sort_order)
            .then_with(|| a.metadata.name.cmp(&b.metadata.name))
    });

    let nodes = state.store.list_nodes().await.unwrap_or_default();
    let pods = state.store.list_workspace_pods().await.unwrap_or_default();
    let capacity = compute_cluster_capacity(&nodes, &pods);

    let items = templates
        .into_iter()
        .map(|t| {
            let availability = compute_template_availability(&t, &capacity);
            let gitops = detect_gitops_manager(&t.metadata).unwrap_or_else(GitOpsInfo::unmanaged);
            CatalogTemplateDto {
                name: t.metadata.name.clone().unwrap_or_default(),
                namespace: t
                    .metadata
                    .namespace
                    .clone()
                    .unwrap_or_else(|| state.config.kubernetes.system_namespace.clone()),
                spec: t.spec,
                availability,
                gitops,
            }
        })
        .collect();

    Ok(Json(items))
}

/// `GET /api/v1/workspaces` – Returns all workspaces owned by the signed-in user.
pub async fn list_workspaces(
    State(state): State<ServerState>,
    principal: Principal,
) -> Result<Json<Vec<WorkspaceDto>>, ApiError> {
    let templates: BTreeMap<String, WorkspaceTemplate> = state
        .store
        .list_templates()
        .await?
        .into_iter()
        .filter_map(|t| t.metadata.name.clone().map(|n| (n, t)))
        .collect();

    let mut workspaces = state.store.list_workspaces().await?;
    workspaces.retain(|w| is_workspace_owner(&principal, w));
    workspaces.sort_by(|a, b| a.metadata.name.cmp(&b.metadata.name));

    let mut dtos = Vec::with_capacity(workspaces.len());
    for ws in workspaces {
        let tpl = templates.get(&ws.spec.template_ref);
        let owner_tok = ensure_owner_selkies_token(&state, &ws, tpl, false).await;
        dtos.push(compute_workspace_dto(
            &state.config,
            &ws,
            tpl,
            None,
            None,
            owner_tok.as_deref(),
        ));
    }

    Ok(Json(dtos))
}

/// `POST /api/v1/workspaces` – Launches a workspace or resumes an existing stopped persistent one.
pub async fn create_workspace(
    State(state): State<ServerState>,
    principal: Principal,
    Json(req): Json<CreateWorkspaceRequest>,
) -> Result<(StatusCode, Json<WorkspaceDto>), ApiError> {
    let can_manage = principal.is_admin()
        || principal.has_any_permission(&["templates.manage", "workspaces.manage"]);
    if !can_manage {
        principal
            .require_permission("workspaces.launch")
            .map_err(|e| ApiError::forbidden(e.to_string()))?;
    }
    let Some(tpl) = state.store.get_template(&req.template_ref).await? else {
        return Err(ApiError::not_found(format!(
            "Template '{}' not found",
            req.template_ref
        )));
    };

    if !tpl.spec.allows_principal_with_manage(
        &principal.subject,
        &principal.username,
        &principal.groups,
        can_manage,
    ) {
        return Err(ApiError::forbidden(format!(
            "Not authorized to launch template '{}'",
            req.template_ref
        )));
    }

    let all_workspaces = state.store.list_workspaces().await?;
    let all_templates: BTreeMap<String, WorkspaceTemplate> = state
        .store
        .list_templates()
        .await?
        .into_iter()
        .filter_map(|t| t.metadata.name.clone().map(|n| (n, t)))
        .collect();
    let quotas = state.store.list_quotas().await?;

    let effective_quota = resolve_effective_quota(&principal, &quotas);
    let usage = evaluate_quota_usage(&principal, &all_workspaces, &all_templates);

    let existing_for_tpl: Vec<&Workspace> = all_workspaces
        .iter()
        .filter(|w| is_workspace_owner(&principal, w) && w.spec.template_ref == req.template_ref)
        .collect();

    if !tpl.spec.allows_multiple_instances() {
        // Return an already-running instance if present.
        if let Some(active) = existing_for_tpl.iter().find(|w| {
            w.spec.desired_state == DesiredState::Running
                && !matches!(
                    w.status.as_ref().map(|s| s.phase),
                    Some(WorkspacePhase::Stopped | WorkspacePhase::Failed)
                )
        }) {
            let owner_tok = ensure_owner_selkies_token(&state, active, Some(&tpl), false).await;
            return Ok((
                StatusCode::OK,
                Json(compute_workspace_dto(
                    &state.config,
                    active,
                    Some(&tpl),
                    None,
                    None,
                    owner_tok.as_deref(),
                )),
            ));
        }

        // Resume an existing stopped persistent workspace to preserve its PVC.
        if tpl.spec.persistence.mode == PersistenceMode::Persistent
            && let Some(stopped) = existing_for_tpl
                .iter()
                .find(|w| w.spec.desired_state == DesiredState::Stopped)
        {
            check_launch_quota(&tpl, false, &usage, effective_quota.as_ref())?;
            let ws_name = stopped.metadata.name.as_deref().unwrap_or_default();
            let updated = state
                .store
                .set_desired_state(ws_name, DesiredState::Running, None, None)
                .await?;
            let owner_tok = ensure_owner_selkies_token(&state, &updated, Some(&tpl), false).await;
            return Ok((
                StatusCode::OK,
                Json(compute_workspace_dto(
                    &state.config,
                    &updated,
                    Some(&tpl),
                    None,
                    None,
                    owner_tok.as_deref(),
                )),
            ));
        }
    }

    check_launch_quota(&tpl, true, &usage, effective_quota.as_ref())?;

    let short_id = &Uuid::new_v4().simple().to_string()[..6];
    let user_slug = sanitize_k8s_name(&principal.username);
    let tpl_slug = sanitize_k8s_name(&req.template_ref);
    let ws_name = sanitize_k8s_name(&format!("ws-{user_slug}-{tpl_slug}-{short_id}"));

    let ephemeral = tpl.spec.persistence.mode == PersistenceMode::Ephemeral;
    let pvc_name = if ephemeral {
        None
    } else if tpl.spec.allows_multiple_instances() && !existing_for_tpl.is_empty() {
        Some(sanitize_k8s_name(&format!(
            "pvc-{user_slug}-{tpl_slug}-{short_id}"
        )))
    } else {
        Some(sanitize_k8s_name(&format!("pvc-{user_slug}-{tpl_slug}")))
    };

    let labels = BTreeMap::from([
        (LABEL_OWNER.to_string(), user_slug),
        (LABEL_TEMPLATE.to_string(), tpl_slug),
    ]);

    let new_ws = Workspace {
        metadata: ObjectMeta {
            name: Some(ws_name),
            namespace: Some(state.config.kubernetes.system_namespace.clone()),
            labels: Some(labels),
            ..Default::default()
        },
        spec: WorkspaceSpec {
            template_ref: req.template_ref,
            owner: WorkspaceOwner {
                uid: principal.subject,
                username: principal.username,
            },
            desired_state: DesiredState::Running,
            ephemeral,
            pvc_name,
            shares: Vec::new(),
            extend_nonce: None,
        },
        status: Some(WorkspaceStatus {
            phase: WorkspacePhase::Pending,
            ..Default::default()
        }),
    };

    let created = state.store.create_workspace(new_ws).await?;
    let owner_tok = ensure_owner_selkies_token(&state, &created, Some(&tpl), false).await;
    Ok((
        StatusCode::CREATED,
        Json(compute_workspace_dto(
            &state.config,
            &created,
            Some(&tpl),
            None,
            None,
            owner_tok.as_deref(),
        )),
    ))
}

/// `GET /api/v1/workspaces/:id` – Fetches a workspace if the user is owner or holds a valid share.
pub async fn get_workspace(
    State(state): State<ServerState>,
    principal: Principal,
    Path(id): Path<String>,
    Query(query): Query<ShareQuery>,
    headers: HeaderMap,
) -> Result<Json<WorkspaceDto>, ApiError> {
    let ws = state
        .store
        .get_workspace(&id)
        .await?
        .ok_or_else(|| ApiError::not_found(format!("Workspace '{id}' not found")))?;

    let share_token = query.share.or_else(|| {
        headers
            .get("X-Keto-Share")
            .and_then(|v| v.to_str().ok())
            .map(ToString::to_string)
    });

    let (eff_share, eff_role) = authorize_view(&principal, &ws, share_token.as_deref())?;
    let tpl = state.store.get_template(&ws.spec.template_ref).await?;
    let owner_tok = if eff_share.is_none() {
        ensure_owner_selkies_token(&state, &ws, tpl.as_ref(), false).await
    } else {
        None
    };

    Ok(Json(compute_workspace_dto(
        &state.config,
        &ws,
        tpl.as_ref(),
        eff_share.as_deref(),
        eff_role,
        owner_tok.as_deref(),
    )))
}

/// `POST /api/v1/workspaces/:id/stop` – Stops a running workspace (preserving PVC if persistent).
pub async fn stop_workspace(
    State(state): State<ServerState>,
    principal: Principal,
    Path(id): Path<String>,
) -> Result<Json<WorkspaceDto>, ApiError> {
    let ws = require_owned_workspace(&state, &principal, &id).await?;
    let updated = state
        .store
        .set_desired_state(&id, DesiredState::Stopped, None, None)
        .await?;
    state.owner_tokens.remove(&id);
    let tpl = state.store.get_template(&ws.spec.template_ref).await?;
    Ok(Json(compute_workspace_dto(
        &state.config,
        &updated,
        tpl.as_ref(),
        None,
        None,
        None,
    )))
}

/// `POST /api/v1/workspaces/:id/extend` – Resets the idle countdown for an active workspace.
pub async fn extend_workspace(
    State(state): State<ServerState>,
    principal: Principal,
    Path(id): Path<String>,
) -> Result<Json<WorkspaceDto>, ApiError> {
    let ws = require_owned_workspace(&state, &principal, &id).await?;
    let tpl = state.store.get_template(&ws.spec.template_ref).await?;
    let idle_dur = tpl
        .as_ref()
        .and_then(|t| parse_duration(&t.spec.lifecycle.idle_timeout).ok())
        .unwrap_or_else(|| chrono::Duration::minutes(30));

    let now = Utc::now();
    let new_deadline = now + idle_dur;
    let nonce = Uuid::new_v4().to_string();
    let updated = state
        .store
        .extend_workspace(&id, nonce, now, new_deadline)
        .await?;
    let owner_tok = ensure_owner_selkies_token(&state, &updated, tpl.as_ref(), false).await;

    Ok(Json(compute_workspace_dto(
        &state.config,
        &updated,
        tpl.as_ref(),
        None,
        None,
        owner_tok.as_deref(),
    )))
}

/// `POST /api/v1/workspaces/:id/reset-pvc` – Requests a clean PVC wipe when `allowUserReset: true`.
pub async fn reset_workspace_pvc(
    State(state): State<ServerState>,
    principal: Principal,
    Path(id): Path<String>,
) -> Result<Json<WorkspaceDto>, ApiError> {
    let ws = require_owned_workspace(&state, &principal, &id).await?;
    if ws.spec.ephemeral {
        return Err(ApiError::bad_request(
            "Cannot reset PVC on an ephemeral workspace".to_string(),
        ));
    }

    let tpl = state
        .store
        .get_template(&ws.spec.template_ref)
        .await?
        .ok_or_else(|| {
            ApiError::not_found(format!("Template '{}' not found", ws.spec.template_ref))
        })?;

    if !tpl.spec.persistence.allow_user_reset {
        return Err(ApiError::forbidden(
            "Template does not allow user-initiated PVC resets".to_string(),
        ));
    }

    let updated = state.store.request_pvc_reset(&id).await?;
    state.owner_tokens.remove(&id);
    Ok(Json(compute_workspace_dto(
        &state.config,
        &updated,
        Some(&tpl),
        None,
        None,
        None,
    )))
}

/// `DELETE /api/v1/workspaces/:id` – Deletes the workspace CRD (and PVC/Pod via operator).
pub async fn delete_workspace(
    State(state): State<ServerState>,
    principal: Principal,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    let _ws = require_owned_workspace(&state, &principal, &id).await?;
    state.owner_tokens.remove(&id);
    state.store.delete_workspace(&id).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// `GET /api/v1/workspaces/:id/events` – Server-Sent Events stream of live workspace lifecycle updates.
pub async fn workspace_events(
    State(state): State<ServerState>,
    principal: Principal,
    Path(id): Path<String>,
    Query(query): Query<ShareQuery>,
    headers: HeaderMap,
) -> Result<Sse<impl Stream<Item = Result<Event, Infallible>>>, ApiError> {
    let ws = state
        .store
        .get_workspace(&id)
        .await?
        .ok_or_else(|| ApiError::not_found(format!("Workspace '{id}' not found")))?;

    let share_token = query.share.or_else(|| {
        headers
            .get("X-Keto-Share")
            .and_then(|v| v.to_str().ok())
            .map(ToString::to_string)
    });
    let (eff_share, eff_role) = authorize_view(&principal, &ws, share_token.as_deref())?;
    let tpl = state.store.get_template(&ws.spec.template_ref).await?;
    let initial_owner_tok = if eff_share.is_none() {
        ensure_owner_selkies_token(&state, &ws, tpl.as_ref(), false).await
    } else {
        None
    };

    let initial_dto = compute_workspace_dto(
        &state.config,
        &ws,
        tpl.as_ref(),
        eff_share.as_deref(),
        eff_role,
        initial_owner_tok.as_deref(),
    );
    let initial_json = serde_json::to_string(&initial_dto).unwrap_or_default();
    let initial_stream = futures::stream::once(std::future::ready(Ok(Event::default()
        .event("workspace")
        .data(initial_json))));

    let rx = state.store.subscribe_workspaces();
    let target_id = id;
    let updates_stream = BroadcastStream::new(rx)
        .filter(move |msg| {
            std::future::ready(matches!(msg, Ok(update) if update.workspace_id == target_id))
        })
        .then(move |msg| {
            let state = state.clone();
            let tpl = tpl.clone();
            let eff_share = eff_share.clone();
            async move {
                let update = msg.ok()?;
                let owner_tok = if eff_share.is_none() {
                    ensure_owner_selkies_token(&state, &update.workspace, tpl.as_ref(), false).await
                } else {
                    None
                };
                let dto = compute_workspace_dto(
                    &state.config,
                    &update.workspace,
                    tpl.as_ref(),
                    eff_share.as_deref(),
                    eff_role,
                    owner_tok.as_deref(),
                );
                let data = serde_json::to_string(&dto).ok()?;
                Some(Ok(Event::default().event("workspace").data(data)))
            }
        })
        .filter_map(std::future::ready);

    let stream = initial_stream.chain(updates_stream);
    Ok(Sse::new(stream).keep_alive(KeepAlive::new().interval(Duration::from_secs(15))))
}

pub(crate) async fn require_owned_workspace(
    state: &ServerState,
    principal: &Principal,
    id: &str,
) -> Result<Workspace, ApiError> {
    let ws = state
        .store
        .get_workspace(id)
        .await?
        .ok_or_else(|| ApiError::not_found(format!("Workspace '{id}' not found")))?;
    if !is_workspace_owner(principal, &ws) {
        return Err(ApiError::forbidden(format!(
            "Workspace '{id}' is owned by another user"
        )));
    }
    Ok(ws)
}

fn authorize_view(
    principal: &Principal,
    ws: &Workspace,
    share_token: Option<&str>,
) -> Result<(Option<String>, Option<ShareRole>), ApiError> {
    if is_workspace_owner(principal, ws) {
        return Ok((None, None));
    }

    let now = Utc::now();
    if let Some(tok) = share_token
        && let Some(grant) = ws.spec.shares.iter().find(|s| s.id == tok)
    {
        if grant.expires_at <= now {
            return Err(ApiError::forbidden("Share link has expired".to_string()));
        }
        if !grant.allowed_users.is_empty()
            && !grant
                .allowed_users
                .iter()
                .any(|u| u == &principal.username || u == &principal.subject)
        {
            return Err(ApiError::forbidden(
                "You are not listed on this share grant".to_string(),
            ));
        }
        return Ok((Some(grant.id.clone()), Some(grant.role)));
    }

    Err(ApiError::forbidden(
        "Access to workspace denied".to_string(),
    ))
}
