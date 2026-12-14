use std::collections::BTreeSet;

use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use chrono::{DateTime, Duration, Utc};
use keto_core::rbac::{PERM_TOKENS_MANAGE, catalog};
use kronos_auth::{AuthMethod, Principal, generate_api_token};
use kronos_http::ApiError;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::routes::ServerState;
use crate::token_store::{ApiTokenRecord, NewApiToken};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateTokenRequest {
    pub name: String,
    #[serde(default)]
    pub scopes: Option<Vec<String>>,
    #[serde(default)]
    pub expires_in_days: Option<i64>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ListTokensResponse {
    pub tokens: Vec<ApiTokenRecord>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateTokenResponse {
    pub token: String,
    pub record: ApiTokenRecord,
}

fn require_tokens_manage(principal: &Principal) -> Result<(), ApiError> {
    if principal.is_admin() || principal.has_permission(PERM_TOKENS_MANAGE) {
        return Ok(());
    }
    Err(ApiError::forbidden(format!(
        "Missing required permission '{PERM_TOKENS_MANAGE}'"
    )))
}

/// A checked token request: `(clean_name, scopes, expires_at)`.
type ValidTokenRequest = (String, Option<Vec<String>>, Option<DateTime<Utc>>);

fn validate_token_request(
    principal: &Principal,
    req: CreateTokenRequest,
) -> Result<ValidTokenRequest, ApiError> {
    if principal.method == AuthMethod::ApiToken {
        return Err(ApiError::forbidden(
            "API tokens cannot create other API tokens".to_string(),
        ));
    }

    let name = req.name.trim().to_string();
    if name.is_empty() || name.len() > 64 {
        return Err(
            ApiError::validation("name must be 1 to 64 characters").field("name", "invalid")
        );
    }

    let expires_at = match req.expires_in_days {
        Some(days) => {
            if !(1..=3650).contains(&days) {
                return Err(
                    ApiError::validation("expiresInDays must be between 1 and 3650")
                        .field("expiresInDays", "out of range"),
                );
            }
            Some(Utc::now() + Duration::days(days))
        }
        None => None,
    };

    let scopes = match req.scopes {
        Some(raw) => {
            let cat = catalog();
            let mut clean = BTreeSet::new();
            for item in raw {
                let key = item.trim();
                if key.is_empty() {
                    continue;
                }
                if !cat.is_valid(key) {
                    return Err(
                        ApiError::validation(format!("unknown permission scope '{key}'"))
                            .field("scopes", "unknown permission"),
                    );
                }
                if !principal.is_admin() && !principal.has_permission(key) {
                    return Err(ApiError::forbidden(format!(
                        "Cannot delegate permission '{key}' that you do not hold"
                    )));
                }
                clean.insert(key.to_string());
            }
            if clean.is_empty() {
                return Err(
                    ApiError::validation("scopes must contain at least one permission")
                        .field("scopes", "empty"),
                );
            }
            Some(clean.into_iter().collect::<Vec<_>>())
        }
        None => None,
    };

    Ok((name, scopes, expires_at))
}

/// `GET /api/v1/tokens` – Lists personal API tokens owned by the authenticated principal.
pub async fn list_tokens(
    State(state): State<ServerState>,
    principal: Principal,
) -> Result<Json<ListTokensResponse>, ApiError> {
    require_tokens_manage(&principal)?;
    let tokens = state.tokens.list_for_subject(&principal.subject).await?;
    Ok(Json(ListTokensResponse { tokens }))
}

/// `POST /api/v1/tokens` – Creates a scoped, optionally expiring personal Bearer API token.
pub async fn create_token(
    State(state): State<ServerState>,
    principal: Principal,
    Json(req): Json<CreateTokenRequest>,
) -> Result<(StatusCode, Json<CreateTokenResponse>), ApiError> {
    require_tokens_manage(&principal)?;
    let (name, scopes, expires_at) = validate_token_request(&principal, req)?;

    let (token, token_hash) = generate_api_token();
    let id = Uuid::new_v4().to_string();
    let token_prefix: String = token.chars().take(10).collect();
    let created_at = Utc::now();

    let record = state
        .tokens
        .create(NewApiToken {
            id,
            subject: principal.subject.clone(),
            username: principal.username.clone(),
            display_name: principal.display_name.clone(),
            groups: principal.groups.clone(),
            name,
            token_prefix,
            token_hash,
            scopes,
            expires_at,
            created_at,
        })
        .await?;

    Ok((
        StatusCode::CREATED,
        Json(CreateTokenResponse { token, record }),
    ))
}

/// `DELETE /api/v1/tokens/{id}` – Revokes a personal API token owned by the authenticated principal.
pub async fn revoke_token(
    State(state): State<ServerState>,
    principal: Principal,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    require_tokens_manage(&principal)?;
    let deleted = state.tokens.revoke(&principal.subject, &id).await?;
    if !deleted {
        return Err(ApiError::not_found(format!("API token '{id}' not found")));
    }
    Ok(StatusCode::NO_CONTENT)
}
