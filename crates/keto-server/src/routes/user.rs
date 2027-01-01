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
    DesiredState, GitOpsInfo, GuestPass, LABEL_OWNER, LABEL_TEMPLATE, PersistenceMode, ShareRole,
    Workspace, WorkspaceOwner, WorkspacePhase, WorkspaceSpec, WorkspaceStatus, WorkspaceTemplate,
    WorkspaceTemplateSpec, detect_gitops_manager, invite_of, parse_duration, sanitize_k8s_name,
};
use kronos_auth::Principal;
use serde::{Deserialize, Serialize};
use tokio_stream::wrappers::BroadcastStream;
use uuid::Uuid;

use crate::capacity::{
    TemplateAvailability, compute_cluster_capacity, compute_template_availability,
};
use crate::preferences::Preferences;
use crate::quota::{
    QuotaSummary, check_launch_quota, evaluate_quota_usage, resolve_effective_quota,
};
use crate::routes::invites::{invite_for, require_place};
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
    pub share_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub share_role: Option<ShareRole>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateWorkspaceRequest {
    pub template_ref: String,
    #[serde(default)]
    pub choice: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct StartWorkspaceRequest {
    /// Another one of the template's choices; without it the last one stays.
    #[serde(default)]
    pub choice: Option<String>,
}

pub(crate) fn check_choice(tpl: &WorkspaceTemplate, choice: Option<&str>) -> Result<(), ApiError> {
    match choice {
        Some(id) if !tpl.spec.offers(id) => Err(ApiError::bad_request(
            "This version is no longer offered. Load the page again and pick another one.",
        )),
        _ => Ok(()),
    }
}

#[derive(Deserialize)]
pub struct ShareQuery {
    pub share: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LogsQuery {
    pub tail_lines: Option<i64>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceLogsResponse {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pod_name: Option<String>,
    pub logs: String,
}

async fn require_user_or_grant(
    state: &ServerState,
    principal: &Principal,
    perms: &[&str],
) -> Result<(), ApiError> {
    if principal.is_admin()
        || principal.has_permission("workspaces.manage")
        || principal.has_any_permission(perms)
    {
        return Ok(());
    }
    if state
        .template_access
        .get()
        .await
        .is_ok_and(|p| p.has_any_grant(principal))
    {
        return Ok(());
    }
    Err(ApiError::forbidden(format!(
        "Missing required permission (one of: {})",
        perms.join(", ")
    )))
}

fn truncate_slug(slug: &str, max_len: usize) -> String {
    let trimmed: String = slug.chars().take(max_len).collect();
    let trimmed = trimmed.trim_end_matches('-');
    if trimmed.is_empty() {
        "x".to_string()
    } else {
        trimmed.to_string()
    }
}

/// `GET /api/v1/quota` – Effective quota and current usage of the signed-in user.
pub async fn get_quota(
    State(state): State<ServerState>,
    principal: Principal,
) -> Result<Json<QuotaResponse>, ApiError> {
    require_user_or_grant(&state, &principal, &["workspaces.read", "quotas.read"]).await?;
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

/// `GET /api/v1/preferences` – What the signed-in person chose for themselves.
pub async fn get_preferences(
    State(state): State<ServerState>,
    principal: Principal,
) -> Result<Json<Preferences>, ApiError> {
    Ok(Json(state.preferences.get(&principal.subject).await?))
}

/// `PUT /api/v1/preferences`
pub async fn put_preferences(
    State(state): State<ServerState>,
    principal: Principal,
    Json(body): Json<Preferences>,
) -> Result<Json<Preferences>, ApiError> {
    // Nothing of a guest is kept
    if invite_of(&principal.subject).is_none() {
        state.preferences.save(&principal.subject, &body).await?;
    }
    Ok(Json(body))
}

/// The template as a guest sees it: only the version of the invitation, nothing about the setup.
fn for_guest(mut tpl: WorkspaceTemplate, choice: Option<&str>) -> WorkspaceTemplate {
    if choice.is_some() {
        tpl.spec.choices.retain(|c| Some(c.id.as_str()) == choice);
    }
    tpl.spec.access = keto_core::AccessSpec::default();
    tpl.spec.persistence.mode = PersistenceMode::Ephemeral;
    tpl.spec.container.env.clear();
    tpl
}

/// `GET /api/v1/templates` – Returns authorized templates with live cluster/GPU availability.
pub async fn list_templates(
    State(state): State<ServerState>,
    principal: Principal,
) -> Result<Json<Vec<CatalogTemplateDto>>, ApiError> {
    let can_manage = principal.is_admin()
        || principal.has_any_permission(&["templates.manage", "workspaces.manage"]);
    let policy = state.template_access.get().await.unwrap_or_default();
    let mut templates = if let Some((invite, tpl)) = invite_for(&state, &principal).await? {
        vec![for_guest(tpl, invite.spec.choice.as_deref())]
    } else {
        if !can_manage
            && !principal.has_permission("templates.read")
            && !policy.has_any_grant(&principal)
        {
            return Err(ApiError::forbidden(
                "Missing required permission: templates.read or app/desktop access grant",
            ));
        }
        let mut all = state.store.list_templates().await?;
        all.retain(|t| {
            let tpl_name = t.metadata.name.as_deref().unwrap_or_default();
            t.spec.allows_principal_with_manage(
                &principal.subject,
                &principal.username,
                &principal.groups,
                can_manage,
            ) || policy.allows_template(&principal, tpl_name)
        });
        all
    };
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

/// `GET /api/v1/templates/:name` – Returns a single authorized template with live availability.
pub async fn get_template(
    State(state): State<ServerState>,
    principal: Principal,
    Path(name): Path<String>,
) -> Result<Json<CatalogTemplateDto>, ApiError> {
    let can_manage = principal.is_admin()
        || principal.has_any_permission(&["templates.manage", "workspaces.manage"]);
    let policy = state.template_access.get().await.unwrap_or_default();
    if !can_manage
        && !principal.has_permission("templates.read")
        && !policy.has_any_grant(&principal)
    {
        return Err(ApiError::forbidden(
            "Missing required permission: templates.read or app/desktop access grant",
        ));
    }
    let Some(tpl) = state.store.get_template(&name).await? else {
        return Err(ApiError::not_found(format!("Template '{name}' not found")));
    };
    if !tpl.spec.allows_principal_with_manage(
        &principal.subject,
        &principal.username,
        &principal.groups,
        can_manage,
    ) && !policy.allows_template(&principal, &name)
    {
        return Err(ApiError::not_found(format!("Template '{name}' not found")));
    }

    let nodes = state.store.list_nodes().await.unwrap_or_default();
    let pods = state.store.list_workspace_pods().await.unwrap_or_default();
    let capacity = compute_cluster_capacity(&nodes, &pods);
    let availability = compute_template_availability(&tpl, &capacity);
    let gitops = detect_gitops_manager(&tpl.metadata).unwrap_or_else(GitOpsInfo::unmanaged);

    Ok(Json(CatalogTemplateDto {
        name: tpl.metadata.name.clone().unwrap_or_default(),
        namespace: tpl
            .metadata
            .namespace
            .clone()
            .unwrap_or_else(|| state.config.kubernetes.system_namespace.clone()),
        spec: tpl.spec,
        availability,
        gitops,
    }))
}

/// `GET /api/v1/workspaces` – Returns workspaces owned by or explicitly shared with the signed-in user.
pub async fn list_workspaces(
    State(state): State<ServerState>,
    principal: Principal,
) -> Result<Json<Vec<WorkspaceDto>>, ApiError> {
    require_user_or_grant(&state, &principal, &["workspaces.read"]).await?;
    let templates: BTreeMap<String, WorkspaceTemplate> = state
        .store
        .list_templates()
        .await?
        .into_iter()
        .filter_map(|t| t.metadata.name.clone().map(|n| (n, t)))
        .collect();

    let now = Utc::now();
    let mut visible: Vec<(Workspace, Option<(String, ShareRole)>)> = Vec::new();
    for ws in state.store.list_workspaces().await? {
        if is_workspace_owner(&principal, &ws) {
            visible.push((ws, None));
        } else {
            let share_info = ws.spec.shares.iter().find_map(|s| {
                if s.expires_at > now
                    && !s.allowed_users.is_empty()
                    && s.allowed_users
                        .iter()
                        .any(|u| u == &principal.username || u == &principal.subject)
                {
                    Some((s.id.clone(), s.role))
                } else {
                    None
                }
            });
            if let Some(info) = share_info {
                visible.push((ws, Some(info)));
            }
        }
    }
    visible.sort_by(|a, b| a.0.metadata.name.cmp(&b.0.metadata.name));

    let mut dtos = Vec::with_capacity(visible.len());
    for (ws, share_info) in visible {
        let tpl = templates.get(&ws.spec.template_ref);
        let (share_tok, share_role, owner_tok) = match share_info {
            Some((tok, role)) => (Some(tok), Some(role), None),
            None => (
                None,
                None,
                ensure_owner_selkies_token(&state, &ws, tpl, false).await,
            ),
        };
        dtos.push(compute_workspace_dto(
            &state.config,
            &ws,
            tpl,
            share_tok.as_deref(),
            share_role,
            owner_tok.as_deref(),
        ));
    }

    Ok(Json(dtos))
}

/// `POST /api/v1/workspaces` – Launches a workspace or resumes an existing stopped persistent one.
pub async fn create_workspace(
    State(state): State<ServerState>,
    principal: Principal,
    Json(mut req): Json<CreateWorkspaceRequest>,
) -> Result<(StatusCode, Json<WorkspaceDto>), ApiError> {
    // Guests of one invitation share its places. Also keeps its end from crossing a start.
    let user_lock = state.launch_lock(invite_of(&principal.subject).unwrap_or(&principal.subject));
    let _launch_guard = user_lock.lock().await;
    let invite = invite_for(&state, &principal).await?.map(|(i, _)| i);
    let can_manage = principal.is_admin()
        || principal.has_any_permission(&["templates.manage", "workspaces.manage"]);
    let policy = state.template_access.get().await.unwrap_or_default();
    if !can_manage
        && !principal.has_permission("workspaces.launch")
        && !policy.has_any_grant(&principal)
    {
        return Err(ApiError::forbidden(
            "Missing required permission: workspaces.launch or app/desktop access grant",
        ));
    }
    let Some(tpl) = state.store.get_template(&req.template_ref).await? else {
        return Err(ApiError::not_found(format!(
            "Template '{}' not found",
            req.template_ref
        )));
    };

    let allowed = match &invite {
        Some(invite) => invite.spec.template_ref == req.template_ref,
        None => {
            tpl.spec.allows_principal_with_manage(
                &principal.subject,
                &principal.username,
                &principal.groups,
                can_manage,
            ) || policy.allows_template(&principal, &req.template_ref)
        }
    };
    if !allowed {
        return Err(ApiError::forbidden(format!(
            "Not authorized to launch template '{}'",
            req.template_ref
        )));
    }
    if let Some(choice) = invite.as_ref().and_then(|i| i.spec.choice.clone()) {
        req.choice = Some(choice);
    }
    check_choice(&tpl, req.choice.as_deref())?;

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

    if invite.is_some() || !tpl.spec.allows_multiple_instances() {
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

        // Resume a stopped or failed persistent workspace. A second one would share its volume.
        if invite.is_none()
            && tpl.spec.persistence.mode == PersistenceMode::Persistent
            && let Some(stopped) = existing_for_tpl
                .iter()
                .find(|w| w.metadata.deletion_timestamp.is_none())
        {
            check_launch_quota(&tpl, false, &usage, effective_quota.as_ref())?;
            let ws_name = stopped.metadata.name.as_deref().unwrap_or_default();
            let updated = state
                .store
                .reset_workspace_for_start(ws_name, req.choice.as_deref())
                .await?;
            state.owner_tokens.remove(ws_name);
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

    let guest = invite.map(|i| {
        let places = i.spec.max_guests;
        let pass = GuestPass {
            invite: i.metadata.name.unwrap_or_default(),
            expires_at: i.spec.expires_at,
        };
        (pass, places)
    });
    // What is left of an earlier try of this guest
    if let Some((_, places)) = &guest {
        require_place(&all_workspaces, *places, &principal)?;
        for name in existing_for_tpl
            .iter()
            .filter_map(|w| w.metadata.name.as_deref())
        {
            match state.store.delete_workspace(name).await {
                Ok(()) | Err(crate::StoreError::NotFound(_)) => {}
                Err(err) => return Err(err.into()),
            }
        }
    }

    // The home of a guest is thrown away with the session
    let ephemeral = guest.is_some() || tpl.spec.persistence.mode == PersistenceMode::Ephemeral;
    check_launch_quota(&tpl, !ephemeral, &usage, effective_quota.as_ref())?;

    let short_id = &Uuid::new_v4().simple().to_string()[..6];
    let user_slug = sanitize_k8s_name(&principal.username);
    let tpl_slug = sanitize_k8s_name(&req.template_ref);
    let u_part = truncate_slug(&user_slug, 20);
    let t_part = truncate_slug(&tpl_slug, 22);
    let ws_name = sanitize_k8s_name(&format!("ws-{u_part}-{t_part}-{short_id}"));

    let pvc_name = if ephemeral {
        None
    } else if tpl.spec.allows_multiple_instances() && !existing_for_tpl.is_empty() {
        Some(sanitize_k8s_name(&format!(
            "pvc-{u_part}-{t_part}-{short_id}"
        )))
    } else {
        let name = sanitize_k8s_name(&format!("pvc-{u_part}-{t_part}"));
        // Different usernames can shorten to the same name; a volume has one owner.
        let taken = all_workspaces.iter().any(|w| {
            w.spec.pvc_name.as_deref() == Some(name.as_str()) && !is_workspace_owner(&principal, w)
        });
        Some(if taken {
            sanitize_k8s_name(&format!("{name}-{short_id}"))
        } else {
            name
        })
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
            choice: req.choice,
            guest: guest.map(|(pass, _)| pass),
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
    require_user_or_grant(&state, &principal, &["workspaces.read"]).await?;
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

/// `POST /api/v1/workspaces/:id/start` – Starts a stopped workspace or retries a failed one.
pub async fn start_workspace(
    State(state): State<ServerState>,
    principal: Principal,
    Path(id): Path<String>,
    req: Option<Json<StartWorkspaceRequest>>,
) -> Result<Json<WorkspaceDto>, ApiError> {
    require_user_or_grant(&state, &principal, &["workspaces.launch"]).await?;
    let Json(mut req) = req.unwrap_or_default();
    let user_lock = state.launch_lock(invite_of(&principal.subject).unwrap_or(&principal.subject));
    let _launch_guard = user_lock.lock().await;
    let invite = invite_for(&state, &principal).await?.map(|(i, _)| i.spec);
    if let Some(choice) = invite.as_ref().and_then(|i| i.choice.clone()) {
        req.choice = Some(choice);
    }

    let ws = require_owned_workspace(&state, &principal, &id).await?;
    let phase = ws.status.as_ref().map(|s| s.phase);
    if ws.metadata.deletion_timestamp.is_some() {
        return Err(ApiError::conflict(
            "Workspace is currently terminating".to_string(),
        ));
    }

    let tpl = state
        .store
        .get_template(&ws.spec.template_ref)
        .await?
        .ok_or_else(|| {
            ApiError::not_found(format!("Template '{}' not found", ws.spec.template_ref))
        })?;
    check_choice(&tpl, req.choice.as_deref())?;

    if ws.spec.desired_state == DesiredState::Stopped
        || matches!(
            phase,
            Some(WorkspacePhase::Stopped | WorkspacePhase::Failed)
        )
    {
        let all_workspaces = state.store.list_workspaces().await?;
        if let Some(invite) = &invite {
            require_place(&all_workspaces, invite.max_guests, &principal)?;
        }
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
        check_launch_quota(&tpl, ws.spec.ephemeral, &usage, effective_quota.as_ref())?;

        let updated = state
            .store
            .reset_workspace_for_start(&id, req.choice.as_deref())
            .await?;
        state.owner_tokens.remove(&id);
        let owner_tok = ensure_owner_selkies_token(&state, &updated, Some(&tpl), false).await;
        return Ok(Json(compute_workspace_dto(
            &state.config,
            &updated,
            Some(&tpl),
            None,
            None,
            owner_tok.as_deref(),
        )));
    }

    let owner_tok = ensure_owner_selkies_token(&state, &ws, Some(&tpl), false).await;
    Ok(Json(compute_workspace_dto(
        &state.config,
        &ws,
        Some(&tpl),
        None,
        None,
        owner_tok.as_deref(),
    )))
}

/// `POST /api/v1/workspaces/:id/stop` – Stops a running workspace (preserving PVC if persistent).
pub async fn stop_workspace(
    State(state): State<ServerState>,
    principal: Principal,
    Path(id): Path<String>,
) -> Result<Json<WorkspaceDto>, ApiError> {
    require_user_or_grant(&state, &principal, &["workspaces.launch"]).await?;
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

/// `POST /api/v1/workspaces/:id/restart` – Deletes the workspace Pod so the operator recreates it cleanly.
pub async fn restart_workspace(
    State(state): State<ServerState>,
    principal: Principal,
    Path(id): Path<String>,
) -> Result<Json<WorkspaceDto>, ApiError> {
    require_user_or_grant(&state, &principal, &["workspaces.launch"]).await?;
    let ws = require_owned_workspace(&state, &principal, &id).await?;
    let phase = ws.status.as_ref().map(|s| s.phase);
    if ws.spec.desired_state == DesiredState::Stopped
        || ws.metadata.deletion_timestamp.is_some()
        || matches!(
            phase,
            Some(WorkspacePhase::Stopped | WorkspacePhase::Failed)
        )
    {
        return Err(ApiError::conflict(
            "Workspace must be running to restart its pod".to_string(),
        ));
    }

    state.store.restart_workspace_pod(&id).await?;
    state.owner_tokens.remove(&id);
    let refreshed = state.store.get_workspace(&id).await?.unwrap_or(ws);
    let tpl = state
        .store
        .get_template(&refreshed.spec.template_ref)
        .await?;
    Ok(Json(compute_workspace_dto(
        &state.config,
        &refreshed,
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
    require_user_or_grant(&state, &principal, &["workspaces.launch"]).await?;
    let ws = require_owned_workspace(&state, &principal, &id).await?;
    let phase = ws.status.as_ref().map(|s| s.phase);
    if ws.spec.desired_state == DesiredState::Stopped
        || matches!(
            phase,
            Some(WorkspacePhase::Stopping | WorkspacePhase::Stopped | WorkspacePhase::Failed)
        )
    {
        return Err(ApiError::conflict(
            "Cannot extend a stopped or failed workspace".to_string(),
        ));
    }
    let tpl = state.store.get_template(&ws.spec.template_ref).await?;
    let idle_dur = tpl
        .as_ref()
        .and_then(|t| parse_duration(&t.spec.lifecycle.idle_timeout).ok())
        .unwrap_or_else(|| chrono::Duration::minutes(30));

    let now = Utc::now();
    let new_deadline = now + idle_dur;
    let updated = state
        .store
        .extend_workspace(&id, ws.metadata.resource_version.clone(), now, new_deadline)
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
    require_user_or_grant(&state, &principal, &["workspaces.launch"]).await?;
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
    require_user_or_grant(&state, &principal, &["workspaces.launch"]).await?;
    let _ws = require_owned_workspace(&state, &principal, &id).await?;
    state.owner_tokens.remove(&id);
    state.store.delete_workspace(&id).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// `GET /api/v1/workspaces/:id/logs` – Fetches recent container logs for the workspace Pod.
pub async fn get_workspace_logs(
    State(state): State<ServerState>,
    principal: Principal,
    Path(id): Path<String>,
    Query(query): Query<LogsQuery>,
) -> Result<Json<WorkspaceLogsResponse>, ApiError> {
    require_user_or_grant(&state, &principal, &["workspaces.read"]).await?;
    let ws = state
        .store
        .get_workspace(&id)
        .await?
        .ok_or_else(|| ApiError::not_found(format!("Workspace '{id}' not found")))?;
    if !is_workspace_owner(&principal, &ws)
        && !principal.is_admin()
        && !principal.has_permission("workspaces.manage")
    {
        return Err(ApiError::forbidden(format!(
            "Workspace '{id}' is owned by another user"
        )));
    }
    let Some(pod_name) = ws.status.as_ref().and_then(|s| s.pod_name.as_deref()) else {
        return Ok(Json(WorkspaceLogsResponse {
            pod_name: None,
            logs: String::new(),
        }));
    };
    let tail = query.tail_lines.unwrap_or(200).clamp(1, 5000);
    let logs = state.store.get_pod_logs(pod_name, tail).await?;
    Ok(Json(WorkspaceLogsResponse {
        pod_name: Some(pod_name.to_string()),
        logs,
    }))
}

/// `GET /api/v1/workspaces/:id/events` – Server-Sent Events stream of live workspace lifecycle updates.
pub async fn workspace_events(
    State(state): State<ServerState>,
    principal: Principal,
    Path(id): Path<String>,
    Query(query): Query<ShareQuery>,
    headers: HeaderMap,
) -> Result<Sse<impl Stream<Item = Result<Event, Infallible>>>, ApiError> {
    require_user_or_grant(&state, &principal, &["workspaces.read"]).await?;
    // Listen first: a change between reading and listening would never reach the browser.
    let rx = state.store.subscribe_workspaces();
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
                if update.deleted {
                    let data = serde_json::json!({ "name": update.workspace_id }).to_string();
                    return Some(Ok(Event::default().event("deleted").data(data)));
                }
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
    // A guest was invited to one app, not to the sessions of others.
    if let Some(tok) = share_token
        && invite_of(&principal.subject).is_none()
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
