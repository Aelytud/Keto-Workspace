use chrono::{DateTime, Utc};
use keto_core::{ShareRole, Workspace, WorkspacePhase, invite_of};
use kronos_auth::Principal;
use thiserror::Error;

/// Effective authorization grant for a workspace stream request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AccessGrant {
    Owner,
    Shared { share_id: String, role: ShareRole },
}

/// Authorization denial reasons (never allowing silent admin bypass on user stream traffic).
#[derive(Debug, Error, PartialEq, Eq)]
pub enum AuthzError {
    #[error("workspace '{0}' is not ready (current phase: {1:?})")]
    WorkspaceNotReady(String, WorkspacePhase),
    #[error("principal '{0}' is not authorized to access workspace '{1}'")]
    Forbidden(String, String),
    #[error("share grant '{0}' has expired")]
    ShareExpired(String),
}

/// Verifies that `principal` owns `workspace` OR holds a valid, unexpired `share_token`.
///
/// Layer 2 zero-trust enforcement: administrators do NOT bypass ownership/share checks here.
pub fn authorize_access(
    principal: &Principal,
    workspace: &Workspace,
    share_token: Option<&str>,
    now: DateTime<Utc>,
) -> Result<AccessGrant, AuthzError> {
    let ws_name = workspace.metadata.name.as_deref().unwrap_or("<unnamed>");

    let phase = workspace
        .status
        .as_ref()
        .map_or(WorkspacePhase::Pending, |s| s.phase);
    if phase != WorkspacePhase::Ready {
        return Err(AuthzError::WorkspaceNotReady(ws_name.to_string(), phase));
    }

    if workspace
        .spec
        .owner
        .is(&principal.subject, &principal.username)
        && !workspace.spec.guest_expired(now)
    {
        return Ok(AccessGrant::Owner);
    }

    // A guest was invited to one app, not to the sessions of others.
    if let Some(token) = share_token
        && invite_of(&principal.subject).is_none()
        && let Some(grant) = workspace.spec.shares.iter().find(|s| s.id == token)
    {
        if grant.expires_at <= now {
            return Err(AuthzError::ShareExpired(grant.id.clone()));
        }
        if !grant.allowed_users.is_empty() {
            let allowed = grant
                .allowed_users
                .iter()
                .any(|u| u == &principal.username || u == &principal.subject);
            if !allowed {
                return Err(AuthzError::Forbidden(
                    principal.username.clone(),
                    ws_name.to_string(),
                ));
            }
        }
        return Ok(AccessGrant::Shared {
            share_id: grant.id.clone(),
            role: grant.role,
        });
    }

    Err(AuthzError::Forbidden(
        principal.username.clone(),
        ws_name.to_string(),
    ))
}
