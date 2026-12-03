use axum::Json;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Authenticated user identity shared by `keto-server` and `keto-proxy`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Principal {
    pub uid: String,
    pub username: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub email: Option<String>,
    #[serde(default)]
    pub groups: Vec<String>,
    #[serde(default)]
    pub is_admin: bool,
}

/// Errors produced during authentication or session handling.
#[derive(Debug, Error)]
pub enum AuthError {
    #[error("unauthenticated: {0}")]
    Unauthenticated(String),
    #[error("forbidden: {0}")]
    Forbidden(String),
    #[error("invalid authentication configuration: {0}")]
    InvalidConfiguration(String),
    #[error("cryptographic error: {0}")]
    Crypto(String),
    #[error("oidc error: {0}")]
    Oidc(String),
}

#[derive(Serialize)]
struct ErrorBody<'a> {
    error: &'a str,
    message: &'a str,
}

impl IntoResponse for AuthError {
    fn into_response(self) -> Response {
        let (status, code, msg) = match &self {
            Self::Unauthenticated(m) => (StatusCode::UNAUTHORIZED, "unauthenticated", m.as_str()),
            Self::Forbidden(m) => (StatusCode::FORBIDDEN, "forbidden", m.as_str()),
            Self::InvalidConfiguration(m) => (
                StatusCode::INTERNAL_SERVER_ERROR,
                "invalid_auth_config",
                m.as_str(),
            ),
            Self::Crypto(m) => (StatusCode::UNAUTHORIZED, "invalid_session", m.as_str()),
            Self::Oidc(m) => (StatusCode::BAD_GATEWAY, "oidc_error", m.as_str()),
        };
        (
            status,
            Json(ErrorBody {
                error: code,
                message: msg,
            }),
        )
            .into_response()
    }
}
