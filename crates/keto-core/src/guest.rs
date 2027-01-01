//! Guests: people without an account who came in with an invitation link.

use chrono::{DateTime, Utc};
use kube::CustomResource;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::workspace::WorkspaceOwner;

/// Ends the username of every guest, so that nobody can pass for a person with an account.
pub const GUEST_SUFFIX: &str = " (guest)";
const SUBJECT_PREFIX: &str = "guest:";

/// Invitation link to one template for people without an account (`GuestInvite` CRD). Its name is the secret of the link.
#[derive(CustomResource, Serialize, Deserialize, Clone, Debug, PartialEq, Eq, JsonSchema)]
#[kube(
    group = "keto.io",
    version = "v1alpha1",
    kind = "GuestInvite",
    namespaced,
    shortname = "kgi"
)]
#[serde(rename_all = "camelCase")]
pub struct GuestInviteSpec {
    pub created_by: WorkspaceOwner,
    /// What the guests read as the name of their host.
    pub host: String,
    /// Groups of the host when the link was made; a directory knows better.
    #[serde(default)]
    pub groups: Vec<String>,
    pub template_ref: String,
    /// The version everyone gets; without it each guest picks one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub choice: Option<String>,
    /// How many guests may play at the same time.
    pub max_guests: u32,
    pub created_at: DateTime<Utc>,
    pub expires_at: DateTime<Utc>,
}

/// Marks the workspace of a guest. It ends with the invitation.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct GuestPass {
    pub invite: String,
    pub expires_at: DateTime<Utc>,
}

#[must_use]
pub fn guest_subject(invite: &str, guest: &str) -> String {
    format!("{SUBJECT_PREFIX}{invite}:{guest}")
}

/// The invitation a subject came in with; `None` for everyone with an account.
#[must_use]
pub fn invite_of(subject: &str) -> Option<&str> {
    subject
        .strip_prefix(SUBJECT_PREFIX)?
        .split_once(':')
        .map(|(invite, _)| invite)
}

/// The name a person typed or has, without the mark of a guest.
#[must_use]
pub fn plain_name(username: &str) -> &str {
    username.strip_suffix(GUEST_SUFFIX).unwrap_or(username)
}
