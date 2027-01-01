use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum_extra::extract::CookieJar;
use chrono::{DateTime, Duration, Utc};
use keto_core::rbac::PERM_WORKSPACES_LAUNCH;
use keto_core::{
    GUEST_SUFFIX, GuestInvite, GuestInviteSpec, Workspace, WorkspaceOwner, WorkspacePhase,
    WorkspaceTemplate, guest_subject, invite_of, plain_name,
};
use kronos_auth::{AuthMethod, PermissionResolver, Principal, Standing};
use kronos_http::ApiError;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::routes::ServerState;
use crate::routes::user::check_choice;

const MAX_GUESTS: u32 = 7;
const MAX_LIVING: usize = 20;
const MAX_DAYS: i64 = 90;
const MAX_NAME: usize = 24;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateInviteRequest {
    pub template_ref: String,
    #[serde(default)]
    pub choice: Option<String>,
    pub max_guests: u32,
    pub expires_at: DateTime<Utc>,
}

/// An invitation as its host sees it.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InviteDto {
    pub id: String,
    pub url: String,
    pub template_ref: String,
    pub choice: Option<String>,
    pub max_guests: u32,
    pub created_at: DateTime<Utc>,
    pub expires_at: DateTime<Utc>,
    /// Names of the guests who have it open now.
    pub guests: Vec<String>,
}

/// An invitation as whoever opens the link sees it, before any sign-in.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InvitationDto {
    pub host: String,
    pub template_ref: String,
    pub app: String,
    pub icon: Option<String>,
    pub category: String,
    pub version: Option<String>,
    pub expires_at: DateTime<Utc>,
}

#[derive(Deserialize)]
pub struct JoinRequest {
    pub name: String,
}

fn ended() -> ApiError {
    ApiError::not_found("This invitation has ended. Ask for a new link.")
}

/// Refuses what is only for people with an account.
pub(crate) fn require_account(principal: &Principal) -> Result<(), ApiError> {
    if invite_of(&principal.subject).is_some() {
        return Err(ApiError::forbidden("Guests cannot do this."));
    }
    Ok(())
}

fn id_of(invite: &GuestInvite) -> &str {
    invite.metadata.name.as_deref().unwrap_or_default()
}

fn plays_with(ws: &Workspace, invite: &str) -> bool {
    ws.spec.guest.as_ref().is_some_and(|g| g.invite == invite)
}

fn has_failed(ws: &Workspace) -> bool {
    ws.status
        .as_ref()
        .is_some_and(|s| s.phase == WorkspacePhase::Failed)
}

/// Refuses a guest while others have all places of the invitation.
pub(crate) fn require_place(
    all: &[Workspace],
    places: u32,
    me: &Principal,
) -> Result<(), ApiError> {
    let invite = invite_of(&me.subject).unwrap_or_default();
    let others = all
        .iter()
        .filter(|w| plays_with(w, invite) && !has_failed(w))
        .filter(|w| !w.spec.owner.is(&me.subject, &me.username))
        .count();
    if others >= places as usize {
        return Err(ApiError::conflict(
            "All places of this invitation are taken right now. Try again when somebody has left.",
        ));
    }
    Ok(())
}

/// Whether `host` may (still) use the template and it allows guests.
async fn may_invite(
    state: &ServerState,
    host: &Principal,
    name: &str,
    tpl: &WorkspaceTemplate,
) -> bool {
    let can_manage =
        host.is_admin() || host.has_any_permission(&["templates.manage", "workspaces.manage"]);
    let policy = state.template_access.get().await.unwrap_or_default();
    tpl.spec.access.guest_invites
        && (tpl.spec.allows_principal_with_manage(
            &host.subject,
            &host.username,
            &host.groups,
            can_manage,
        ) || policy.allows_template(host, name))
}

/// The invitation and its template while it is alive: not over, the template still takes guests, and
/// the host could still use it themselves.
async fn living(
    state: &ServerState,
    id: &str,
) -> Result<(GuestInvite, WorkspaceTemplate), ApiError> {
    let well_formed = id.strip_prefix("inv-").is_some_and(|rest| {
        rest.len() == 32
            && rest
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    });
    if !well_formed {
        return Err(ended());
    }
    let invite = state.invites.get(id).await?.ok_or_else(ended)?;
    let spec = &invite.spec;
    if spec.expires_at <= Utc::now() {
        return Err(ended());
    }
    let tpl = state
        .store
        .get_template(&spec.template_ref)
        .await?
        .ok_or_else(ended)?;

    let host = |groups| {
        Principal::new(
            &spec.created_by.uid,
            &spec.created_by.username,
            groups,
            AuthMethod::Oidc,
            &state.config.auth.roles,
        )
    };
    let mut principal = host(spec.groups.clone());
    match state.rbac.standing(&principal, None).await {
        Standing::Gone => return Err(ended()),
        Standing::Member { groups } => principal = host(groups),
        Standing::Unknown => {}
    }
    principal.permissions = state
        .rbac
        .resolve_permissions(&principal)
        .await
        .map_err(ApiError::internal)?;
    if !may_invite(state, &principal, &spec.template_ref, &tpl).await {
        return Err(ended());
    }
    Ok((invite, tpl))
}

/// The living invitation a guest came in with; `None` for people with an account.
pub(crate) async fn invite_for(
    state: &ServerState,
    principal: &Principal,
) -> Result<Option<(GuestInvite, WorkspaceTemplate)>, ApiError> {
    match invite_of(&principal.subject) {
        Some(id) => living(state, id).await.map(Some),
        None => Ok(None),
    }
}

fn dto(state: &ServerState, invite: &GuestInvite, all: &[Workspace]) -> InviteDto {
    let (id, spec) = (id_of(invite), &invite.spec);
    InviteDto {
        id: id.to_string(),
        url: state.config.portal_invite_url(id),
        template_ref: spec.template_ref.clone(),
        choice: spec.choice.clone(),
        max_guests: spec.max_guests,
        created_at: spec.created_at,
        expires_at: spec.expires_at,
        guests: all
            .iter()
            .filter(|w| plays_with(w, id))
            .map(|w| plain_name(&w.spec.owner.username).to_string())
            .collect(),
    }
}

fn is_host(principal: &Principal, invite: &GuestInvite) -> bool {
    invite
        .spec
        .created_by
        .is(&principal.subject, &principal.username)
}

/// `GET /api/v1/invites` – The living invitations of the signed-in user.
pub async fn list_invites(
    State(state): State<ServerState>,
    principal: Principal,
) -> Result<Json<Vec<InviteDto>>, ApiError> {
    require_account(&principal)?;
    let now = Utc::now();
    let mut mine = state.invites.list().await?;
    mine.retain(|i| is_host(&principal, i) && i.spec.expires_at > now);
    mine.sort_by_key(|i| std::cmp::Reverse(i.spec.created_at));
    let all = state.store.list_workspaces().await?;
    Ok(Json(mine.iter().map(|i| dto(&state, i, &all)).collect()))
}

/// `POST /api/v1/invites` – Creates an invitation link, for everyone who may use the template.
pub async fn create_invite(
    State(state): State<ServerState>,
    principal: Principal,
    Json(req): Json<CreateInviteRequest>,
) -> Result<(StatusCode, Json<InviteDto>), ApiError> {
    require_account(&principal)?;
    // A token that may only read must not open the door for others.
    if let Some(scopes) = &principal.token_scopes
        && !scopes.contains(PERM_WORKSPACES_LAUNCH)
        && !scopes.contains("*")
    {
        return Err(ApiError::forbidden(
            "Missing required permission: workspaces.launch",
        ));
    }
    let tpl = state.store.get_template(&req.template_ref).await?;
    let Some(tpl) = tpl else {
        return Err(ApiError::not_found("There is no such app."));
    };
    if !may_invite(&state, &principal, &req.template_ref, &tpl).await {
        return Err(ApiError::forbidden("You cannot invite guests to this app."));
    }
    check_choice(&tpl, req.choice.as_deref())?;
    if !(1..=MAX_GUESTS).contains(&req.max_guests) {
        return Err(ApiError::bad_request(format!(
            "Between 1 and {MAX_GUESTS} guests can play at the same time."
        )));
    }
    let now = Utc::now();
    if req.expires_at <= now || req.expires_at > now + Duration::days(MAX_DAYS) {
        return Err(ApiError::bad_request(format!(
            "The end has to lie in the next {MAX_DAYS} days."
        )));
    }

    let mut living = 0;
    for old in state.invites.list().await? {
        if old.spec.expires_at <= now {
            state.invites.delete(id_of(&old)).await?;
        } else if is_host(&principal, &old) {
            living += 1;
        }
    }
    if living >= MAX_LIVING {
        return Err(ApiError::conflict(
            "You have too many open invitations. Remove one first.",
        ));
    }

    let host = principal
        .display_name
        .clone()
        .filter(|n| !n.trim().is_empty())
        .unwrap_or_else(|| principal.username.clone());
    let spec = GuestInviteSpec {
        created_by: WorkspaceOwner {
            uid: principal.subject,
            username: principal.username,
        },
        host,
        groups: principal.groups,
        template_ref: req.template_ref,
        choice: req.choice,
        max_guests: req.max_guests,
        created_at: now,
        expires_at: req.expires_at,
    };
    let id = format!("inv-{}", Uuid::new_v4().simple());
    let made = state.invites.create(&id, spec).await?;
    Ok((StatusCode::CREATED, Json(dto(&state, &made, &[]))))
}

/// `DELETE /api/v1/invites/:id` – Ends an invitation and closes what its guests have open.
pub async fn delete_invite(
    State(state): State<ServerState>,
    principal: Principal,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    require_account(&principal)?;
    let invite = state.invites.get(&id).await?.ok_or_else(ended)?;
    if !is_host(&principal, &invite)
        && !principal.is_admin()
        && !principal.has_permission("workspaces.manage")
    {
        return Err(ended());
    }
    // A guest who is starting right now must not slip through.
    let lock = state.launch_lock(&id);
    let _guard = lock.lock().await;
    state.invites.delete(&id).await?;
    for ws in state.store.list_workspaces().await? {
        if let Some(name) = ws.metadata.name.as_deref().filter(|_| plays_with(&ws, &id)) {
            match state.store.delete_workspace(name).await {
                Ok(()) | Err(crate::StoreError::NotFound(_)) => {}
                Err(err) => return Err(err.into()),
            }
        }
    }
    Ok(StatusCode::NO_CONTENT)
}

/// `GET /api/v1/invites/:id` – What a link is for. Needs no sign-in, the id is the secret.
pub async fn get_invitation(
    State(state): State<ServerState>,
    Path(id): Path<String>,
) -> Result<Json<InvitationDto>, ApiError> {
    let (invite, tpl) = living(&state, &id).await?;
    let spec = invite.spec;
    let version = tpl
        .spec
        .choices
        .iter()
        .find(|c| Some(&c.id) == spec.choice.as_ref())
        .map(|c| match &c.group {
            Some(group) => format!("{group}, {}", c.name),
            None => c.name.clone(),
        });
    Ok(Json(InvitationDto {
        host: spec.host,
        template_ref: spec.template_ref,
        app: tpl.spec.display_name,
        icon: tpl.spec.icon,
        category: tpl.spec.category,
        version,
        expires_at: spec.expires_at,
    }))
}

/// `POST /api/v1/invites/:id/join` – Signs a guest in under the name they typed.
pub async fn join_invite(
    State(state): State<ServerState>,
    principal: Option<Principal>,
    Path(id): Path<String>,
    jar: CookieJar,
    Json(req): Json<JoinRequest>,
) -> Result<(CookieJar, StatusCode), ApiError> {
    living(&state, &id).await?;
    match principal.as_ref().map(|p| invite_of(&p.subject)) {
        // Back again: the same guest keeps what is open.
        Some(Some(known)) if known == id => return Ok((jar, StatusCode::NO_CONTENT)),
        Some(None) => {
            return Err(ApiError::conflict(
                "You are signed in with an account already.",
            ));
        }
        _ => {}
    }
    let name = req.name.trim();
    let fine = |c: char| c.is_alphanumeric() || matches!(c, ' ' | '-' | '_' | '.');
    if name.is_empty() || name.chars().count() > MAX_NAME || !name.chars().all(fine) {
        return Err(ApiError::bad_request(format!(
            "A name has up to {MAX_NAME} letters, digits or spaces."
        )));
    }
    let auth = state
        .auth
        .as_ref()
        .ok_or_else(|| ApiError::internal(anyhow::anyhow!("no authenticator for guests")))?;
    let guest = &Uuid::new_v4().simple().to_string()[..12];
    let mut principal = Principal::new(
        guest_subject(&id, guest),
        format!("{name}{GUEST_SUFFIX}"),
        Vec::new(),
        AuthMethod::Local,
        &state.config.auth.roles,
    );
    principal.display_name = Some(name.to_string());
    Ok((auth.sign_in(jar, principal, None)?, StatusCode::NO_CONTENT))
}
