pub mod activity;
pub mod authz;
pub mod cache;
pub mod proxy;
pub mod routing;

pub use activity::{
    ActivityReporter, ActivityTracker, ConnectionGuard, KubeActivityReporter, NoopActivityReporter,
};
pub use authz::{AccessGrant, AuthzError, authorize_access};
pub use cache::{
    CachedWorkspace, InMemoryWorkspaceCache, KubeWorkspaceCache, UpstreamCredentials,
    WorkspaceLookup,
};
pub use proxy::{ProxyState, build_proxy_router, run_proxy, sanitize_upstream_headers};
pub use routing::{
    MatchedRoutingMode, RouteTarget, extract_share_token, extract_target, strip_share_query_param,
};

#[cfg(test)]
mod tests {
    use axum::http::{HeaderMap, Uri};
    use chrono::{Duration, Utc};
    use k8s_openapi::apimachinery::pkg::apis::meta::v1::ObjectMeta;
    use keto_core::{
        DesiredState, ProxyRoutingMode, ShareGrant, ShareRole, Workspace, WorkspaceOwner,
        WorkspacePhase, WorkspaceSpec, WorkspaceStatus,
    };
    use kronos_auth::Principal;

    use super::*;

    /// Forward-auth principal; the `admins` group maps to the `admin` role.
    fn principal(
        subject: impl Into<String>,
        username: impl Into<String>,
        groups: Vec<String>,
    ) -> Principal {
        let roles =
            std::collections::BTreeMap::from([("admin".to_string(), vec!["admins".to_string()])]);
        Principal::new(
            subject,
            username,
            groups,
            kronos_auth::AuthMethod::ForwardAuth,
            &roles,
        )
    }

    fn ready_workspace(owner: &str, uid: &str) -> Workspace {
        Workspace {
            metadata: ObjectMeta {
                name: Some("ws-alice-desktop-a1b2".to_string()),
                namespace: Some("keto-system".to_string()),
                ..Default::default()
            },
            spec: WorkspaceSpec {
                template_ref: "debian-desktop".to_string(),
                owner: WorkspaceOwner {
                    uid: uid.to_string(),
                    username: owner.to_string(),
                },
                desired_state: DesiredState::Running,
                ephemeral: false,
                pvc_name: None,
                shares: vec![],
                extend_nonce: None,
                choice: None,
                guest: None,
            },
            status: Some(WorkspaceStatus {
                phase: WorkspacePhase::Ready,
                ..Default::default()
            }),
        }
    }

    #[test]
    fn routing_extracts_subdomain_and_path_safely() {
        let mut headers = HeaderMap::new();
        headers.insert(
            "host",
            "ws-alice-desktop-a1b2.ws.keto.local".parse().unwrap(),
        );
        let uri: Uri = "/vnc/index.html?autoconnect=1".parse().unwrap();

        let target =
            extract_target(ProxyRoutingMode::Both, "ws.keto.local", &headers, &uri).unwrap();
        assert_eq!(
            target,
            RouteTarget::Workspace {
                workspace_id: "ws-alice-desktop-a1b2".to_string(),
                upstream_path_and_query: "/vnc/index.html?autoconnect=1".to_string(),
                matched_mode: MatchedRoutingMode::Subdomain,
            }
        );

        let path_headers = HeaderMap::new();
        let uri_no_slash: Uri = "/s/ws-alice-desktop-a1b2".parse().unwrap();
        assert_eq!(
            extract_target(
                ProxyRoutingMode::Path,
                "ws.keto.local",
                &path_headers,
                &uri_no_slash
            ),
            Some(RouteTarget::RedirectToTrailingSlash {
                location: "/s/ws-alice-desktop-a1b2/".to_string(),
            })
        );

        let uri_path: Uri = "/s/ws-alice-desktop-a1b2/websockify?token=abc"
            .parse()
            .unwrap();
        assert_eq!(
            extract_target(
                ProxyRoutingMode::Path,
                "ws.keto.local",
                &path_headers,
                &uri_path
            ),
            Some(RouteTarget::Workspace {
                workspace_id: "ws-alice-desktop-a1b2".to_string(),
                upstream_path_and_query: "/s/ws-alice-desktop-a1b2/websockify?token=abc"
                    .to_string(),
                matched_mode: MatchedRoutingMode::Path,
            })
        );

        // SSRF / path-traversal style ID rejected
        let evil: Uri = "/s/..%2Fevil/foo".parse().unwrap();
        assert!(
            extract_target(
                ProxyRoutingMode::Both,
                "ws.keto.local",
                &path_headers,
                &evil
            )
            .is_none()
        );
    }

    #[test]
    fn authorization_enforces_owner_shares_and_no_admin_bypass() {
        let now = Utc::now();
        let mut ws = ready_workspace("alice", "u-alice");
        ws.spec.shares.push(ShareGrant {
            id: "shr-valid".to_string(),
            role: ShareRole::Viewer,
            created_by: "alice".to_string(),
            created_at: Some(now - Duration::minutes(1)),
            expires_at: now + Duration::minutes(30),
            allowed_users: vec![],
        });
        ws.spec.shares.push(ShareGrant {
            id: "shr-expired".to_string(),
            role: ShareRole::Controller,
            created_by: "alice".to_string(),
            created_at: Some(now - Duration::hours(2)),
            expires_at: now - Duration::minutes(1),
            allowed_users: vec![],
        });

        let alice = principal("u-alice".to_string(), "alice".to_string(), vec![]);
        assert_eq!(
            authorize_access(&alice, &ws, None, now).unwrap(),
            AccessGrant::Owner
        );

        // Admin without ownership or share is STILL forbidden
        let evil_admin = principal(
            "u-admin".to_string(),
            "admin".to_string(),
            vec!["admins".to_string()],
        );
        assert!(matches!(
            authorize_access(&evil_admin, &ws, None, now),
            Err(AuthzError::Forbidden(_, _))
        ));

        // Valid share works
        let bob = principal("u-bob".to_string(), "bob".to_string(), vec![]);
        assert_eq!(
            authorize_access(&bob, &ws, Some("shr-valid"), now).unwrap(),
            AccessGrant::Shared {
                share_id: "shr-valid".to_string(),
                role: ShareRole::Viewer
            }
        );

        // Expired share fails
        assert!(matches!(
            authorize_access(&bob, &ws, Some("shr-expired"), now),
            Err(AuthzError::ShareExpired(_))
        ));
    }

    #[test]
    fn a_guest_gets_only_the_own_session_and_only_until_the_invitation_ends() {
        let now = Utc::now();
        let subject = keto_core::guest_subject("inv-1", "abc");
        let guest = principal(subject.clone(), "Bob (guest)", vec![]);
        let mut own = ready_workspace("Bob (guest)", &subject);
        own.spec.guest = Some(keto_core::GuestPass {
            invite: "inv-1".to_string(),
            expires_at: now + Duration::hours(1),
        });
        assert_eq!(
            authorize_access(&guest, &own, None, now).unwrap(),
            AccessGrant::Owner
        );
        assert!(authorize_access(&guest, &own, None, now + Duration::hours(1)).is_err());

        let mut other = ready_workspace("alice", "u-alice");
        other.spec.shares.push(ShareGrant {
            id: "shr-open".to_string(),
            role: ShareRole::Viewer,
            created_by: "alice".to_string(),
            created_at: Some(now),
            expires_at: now + Duration::hours(1),
            allowed_users: vec![],
        });
        assert!(authorize_access(&guest, &other, Some("shr-open"), now).is_err());
    }

    #[test]
    fn strips_authorization_merges_cookies_and_strips_share_param() {
        let cfg = keto_core::Config::default();
        let auth = kronos_auth::Auth::builder(cfg.auth.clone(), &cfg.server)
            .build()
            .unwrap();
        let mut headers = HeaderMap::new();
        headers.insert("authorization", "Bearer super-secret-jwt".parse().unwrap());
        headers.append("cookie", "__Host-session=abc; foo=1".parse().unwrap());
        headers.append("cookie", "bar=2".parse().unwrap());

        let out = sanitize_upstream_headers(
            &headers,
            &UpstreamCredentials::TokenMode {
                master_token: "m".into(),
            },
            &auth,
        );
        assert!(!out.contains_key("authorization"));
        assert_eq!(out.get("cookie").unwrap().to_str().unwrap(), "foo=1; bar=2");

        assert_eq!(
            strip_share_query_param("/vnc?share=shr-1&autoconnect=1"),
            "/vnc?autoconnect=1"
        );
        assert_eq!(strip_share_query_param("/?share=shr-1"), "/");
    }
}
