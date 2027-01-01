#![allow(clippy::unwrap_used, clippy::too_many_lines)]

use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::sync::Arc;

use axum::body::Body;
use axum::extract::ConnectInfo;
use axum::http::{Request, StatusCode};
use k8s_openapi::apimachinery::pkg::apis::meta::v1::ObjectMeta;
use keto_core::{
    AccessSpec, ApiTokenSpec, Config, ContainerSpec, LifecycleSpec, PersistenceMode,
    PersistenceSpec, QuotaLimits, QuotaScope, QuotaScopeType, ResourceQuantities,
    WorkspaceNetworkPolicy, WorkspaceNetworkPolicySpec, WorkspaceQuota, WorkspaceQuotaSpec,
    WorkspaceResourcesSpec, WorkspaceTemplate, WorkspaceTemplateSpec, build_rbac_service,
    rbac::DEFAULT_ACCESS_PERMISSIONS,
};
use keto_server::{
    ControlPlaneStore, GuestAwareResolver, InMemoryApiTokenStore, InMemoryControlPlaneStore,
    InMemoryInviteStore, InMemoryPreferencesStore, InMemoryTemplateAccessStore, KetoTokenVerifier,
    ServerState,
};
use kronos_auth::{Auth, hash_api_token};
use kronos_rbac::MemoryRbacStore;
use tower::ServiceExt;

async fn setup_app() -> (axum::Router, InMemoryControlPlaneStore) {
    let (app, store, _tokens) = setup_app_with_tokens().await;
    (app, store)
}

async fn setup_app_with_tokens() -> (
    axum::Router,
    InMemoryControlPlaneStore,
    InMemoryApiTokenStore,
) {
    let mut cfg = Config::default();
    cfg.auth.roles = BTreeMap::from([("admin".to_string(), vec!["admins".to_string()])]);
    cfg.auth.forward_auth.enabled = true;
    // Sessions for guests
    cfg.auth.local.enabled = true;
    cfg.auth.session.secret = Some("0123456789abcdef0123456789abcdef0123456789abcdef".to_string());
    cfg.auth.session.secure = false;
    cfg.auth.forward_auth.trusted_proxies = vec!["127.0.0.1/32".parse().unwrap()];
    let rbac = build_rbac_service(Arc::new(MemoryRbacStore::new()), &cfg);
    rbac.ensure_defaults().await.unwrap();
    rbac.upsert_group(
        "workspace-users",
        Some("Test workspace users".to_string()),
        DEFAULT_ACCESS_PERMISSIONS
            .iter()
            .map(ToString::to_string)
            .collect(),
    )
    .await
    .unwrap();
    let token_store = InMemoryApiTokenStore::new();
    let invites = InMemoryInviteStore::default();
    let auth = Auth::builder(cfg.auth.clone(), &cfg.server)
        .permission_resolver(Arc::new(GuestAwareResolver::new(
            rbac.clone(),
            Arc::new(invites.clone()),
        )))
        .api_tokens(Arc::new(KetoTokenVerifier::new(Arc::new(
            token_store.clone(),
        ))))
        .build()
        .unwrap();
    let server = kronos_http::Server::new(cfg.server.clone());

    let store = InMemoryControlPlaneStore::new();

    // Public/users template (with reset disabled)
    let mut tpl_browser = sample_tpl("firefox-ephemeral", false, false);
    tpl_browser.spec.access = AccessSpec {
        allowed_groups: vec!["workspace-users".to_string()],
        allowed_users: vec![],
        guest_invites: false,
    };
    store.upsert_template(tpl_browser).await.unwrap();

    // Persistent template (allowUserReset = true)
    let mut tpl_desktop = sample_tpl("debian-desktop", true, true);
    tpl_desktop.spec.selkies.token_mode = true;
    tpl_desktop.spec.access = AccessSpec {
        allowed_groups: vec!["workspace-users".to_string()],
        allowed_users: vec![],
        guest_invites: false,
    };
    // Mark as Flux-managed to test GitOps write-protection!
    tpl_desktop.metadata.annotations = Some(BTreeMap::from([(
        "kustomize.toolkit.fluxcd.io/name".to_string(),
        "keto-templates".to_string(),
    )]));
    store.upsert_template(tpl_desktop).await.unwrap();

    // Admin-only template
    let mut tpl_admin = sample_tpl("admin-ops", false, false);
    tpl_admin.spec.access = AccessSpec {
        allowed_groups: vec!["admins".to_string()],
        allowed_users: vec![],
        guest_invites: false,
    };
    store.upsert_template(tpl_admin).await.unwrap();

    // Default quota: max 1 concurrent workspace
    store
        .upsert_quota(WorkspaceQuota {
            metadata: ObjectMeta {
                name: Some("default-users".to_string()),
                ..Default::default()
            },
            spec: WorkspaceQuotaSpec {
                scope: QuotaScope {
                    scope_type: QuotaScopeType::Default,
                    subject: None,
                },
                limits: QuotaLimits {
                    max_concurrent_workspaces: Some(1),
                    max_persistent_workspaces: Some(1),
                    ..Default::default()
                },
            },
        })
        .await
        .unwrap();

    store
        .upsert_network_policy(WorkspaceNetworkPolicy {
            metadata: ObjectMeta {
                name: Some("internet-only".to_string()),
                ..Default::default()
            },
            spec: WorkspaceNetworkPolicySpec::default(),
        })
        .await
        .unwrap();

    let state = ServerState::new(
        Arc::new(cfg),
        Arc::new(store.clone()),
        keto_server::SelkiesTokenClient::new(),
        rbac,
        Arc::new(token_store.clone()),
        Arc::new(InMemoryTemplateAccessStore::new()),
        Arc::new(InMemoryPreferencesStore::default()),
    )
    .with_guests(Arc::new(invites), auth.clone());

    // The production stack: Kronos middleware + auth + Keto routes.
    (
        server.app(auth.install(keto_server::router(state))),
        store,
        token_store,
    )
}

fn sample_tpl(name: &str, persistent: bool, allow_reset: bool) -> WorkspaceTemplate {
    WorkspaceTemplate {
        metadata: ObjectMeta {
            name: Some(name.to_string()),
            namespace: Some("keto-system".to_string()),
            ..Default::default()
        },
        spec: WorkspaceTemplateSpec {
            display_name: name.to_string(),
            description: None,
            category: "Desktop".to_string(),
            icon: None,
            tags: vec![],
            sort_order: 1,
            container: ContainerSpec {
                image: "ghcr.io/linuxserver/webtop:latest".to_string(),
                image_pull_policy: "IfNotPresent".to_string(),
                shm_size: "1Gi".to_string(),
                command: vec![],
                args: vec![],
                env: vec![],
                image_pull_secrets: vec![],
                security: keto_core::ContainerSecuritySpec::default(),
            },
            selkies: keto_core::SelkiesSpec::default(),
            persistence: PersistenceSpec {
                mode: if persistent {
                    PersistenceMode::Persistent
                } else {
                    PersistenceMode::Ephemeral
                },
                storage_class_name: None,
                size: "10Gi".to_string(),
                mount_path: "/config".to_string(),
                allow_user_reset: allow_reset,
            },
            resources: WorkspaceResourcesSpec {
                requests: ResourceQuantities {
                    cpu: "500m".to_string(),
                    memory: "1Gi".to_string(),
                },
                limits: ResourceQuantities {
                    cpu: "2".to_string(),
                    memory: "4Gi".to_string(),
                },
                gpu: None,
                node_selector: BTreeMap::new(),
                tolerations: vec![],
                runtime_class_name: None,
            },
            prepull: false,
            lifecycle: LifecycleSpec::default(),
            access: AccessSpec::default(),
            network_policy_ref: None,
            pod_annotations: BTreeMap::new(),
            volumes: vec![],
            choices: vec![],
        },
    }
}

fn req_as(
    user: &str,
    groups: &str,
    method: &str,
    uri: &str,
    body: Option<serde_json::Value>,
) -> Request<Body> {
    let mut builder = Request::builder()
        .method(method)
        .uri(uri)
        .header("X-authentik-username", user)
        .header("X-authentik-uid", format!("uid-{user}"))
        .header("X-authentik-groups", groups);

    let body = if let Some(json) = body {
        builder = builder.header("Content-Type", "application/json");
        Body::from(serde_json::to_vec(&json).unwrap())
    } else {
        Body::empty()
    };

    let mut req = builder.body(body).unwrap();
    req.extensions_mut()
        .insert(ConnectInfo(SocketAddr::from(([127, 0, 0, 1], 5555))));
    req
}

async fn read_json(resp: axum::response::Response) -> serde_json::Value {
    let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
        .await
        .unwrap();
    serde_json::from_slice(&bytes).unwrap()
}

#[tokio::test]
async fn catalog_quota_reset_sharing_admin_and_gitops_protection() {
    let (app, _store) = setup_app().await;

    // 1. Alice (non-admin) sees only workspace-users templates, NOT admin-ops
    let resp = app
        .clone()
        .oneshot(req_as(
            "alice",
            "workspace-users",
            "GET",
            "/api/v1/templates",
            None,
        ))
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let tpls = read_json(resp).await;
    let names: Vec<&str> = tpls
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, vec!["debian-desktop", "firefox-ephemeral"]);

    // 2. Alice launches debian-desktop -> 201 Created
    let resp = app
        .clone()
        .oneshot(req_as(
            "alice",
            "workspace-users",
            "POST",
            "/api/v1/workspaces",
            Some(serde_json::json!({ "templateRef": "debian-desktop" })),
        ))
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::CREATED);
    let ws = read_json(resp).await;
    assert!(ws.get("shareId").is_none());
    let ws_name = ws["name"].as_str().unwrap().to_string();

    // 3. Second concurrent workspace blocked by default quota (maxConcurrentWorkspaces: 1) -> 429
    let resp_quota = app
        .clone()
        .oneshot(req_as(
            "alice",
            "workspace-users",
            "POST",
            "/api/v1/workspaces",
            Some(serde_json::json!({ "templateRef": "firefox-ephemeral" })),
        ))
        .await
        .unwrap();
    assert_eq!(resp_quota.status(), StatusCode::TOO_MANY_REQUESTS);

    // 4. Alice extends and resets PVC cleanly
    let resp_ext = app
        .clone()
        .oneshot(req_as(
            "alice",
            "workspace-users",
            "POST",
            &format!("/api/v1/workspaces/{ws_name}/extend"),
            None,
        ))
        .await
        .unwrap();
    assert_eq!(resp_ext.status(), StatusCode::OK);

    let resp_reset = app
        .clone()
        .oneshot(req_as(
            "alice",
            "workspace-users",
            "POST",
            &format!("/api/v1/workspaces/{ws_name}/reset-pvc"),
            None,
        ))
        .await
        .unwrap();
    assert_eq!(resp_reset.status(), StatusCode::OK);

    // 5. Alice creates a Viewer share for Bob; Bob accesses it, then revocation cuts access
    let resp_share = app
        .clone()
        .oneshot(req_as(
            "alice",
            "workspace-users",
            "POST",
            &format!("/api/v1/workspaces/{ws_name}/shares"),
            Some(serde_json::json!({
                "role": "Viewer",
                "expiresInMinutes": 60,
                "allowedUsers": ["bob"]
            })),
        ))
        .await
        .unwrap();
    assert_eq!(resp_share.status(), StatusCode::CREATED);
    let share_dto = read_json(resp_share).await;
    let share_id = share_dto["grant"]["id"].as_str().unwrap().to_string();

    let resp_bob = app
        .clone()
        .oneshot(req_as(
            "bob",
            "workspace-users",
            "GET",
            &format!("/api/v1/workspaces/{ws_name}?share={share_id}"),
            None,
        ))
        .await
        .unwrap();
    assert_eq!(resp_bob.status(), StatusCode::OK);
    // Another share may allow more than Bob's, so he does not learn its id.
    let seen = read_json(resp_bob).await;
    assert_eq!(seen["shareId"], share_id.as_str());
    assert_eq!(seen["spec"]["shares"], serde_json::json!([]));

    // Bob sees the explicitly shared workspace in GET /api/v1/workspaces
    let resp_bob_list = app
        .clone()
        .oneshot(req_as(
            "bob",
            "workspace-users",
            "GET",
            "/api/v1/workspaces",
            None,
        ))
        .await
        .unwrap();
    assert_eq!(resp_bob_list.status(), StatusCode::OK);
    let bob_ws_list = read_json(resp_bob_list).await;
    let shared_entry = bob_ws_list
        .as_array()
        .unwrap()
        .iter()
        .find(|w| w["name"].as_str() == Some(ws_name.as_str()))
        .expect("shared workspace should appear in bob's list");
    assert_eq!(shared_entry["shareId"].as_str(), Some(share_id.as_str()));
    assert_eq!(shared_entry["shareRole"].as_str(), Some("Viewer"));

    // Revoke share -> Bob immediately forbidden
    let resp_revoke = app
        .clone()
        .oneshot(req_as(
            "alice",
            "workspace-users",
            "DELETE",
            &format!("/api/v1/workspaces/{ws_name}/shares/{share_id}"),
            None,
        ))
        .await
        .unwrap();
    assert_eq!(resp_revoke.status(), StatusCode::NO_CONTENT);

    let resp_bob_after = app
        .clone()
        .oneshot(req_as(
            "bob",
            "workspace-users",
            "GET",
            &format!("/api/v1/workspaces/{ws_name}?share={share_id}"),
            None,
        ))
        .await
        .unwrap();
    assert_eq!(resp_bob_after.status(), StatusCode::FORBIDDEN);

    // 6. Non-admin gets 403 on admin routes
    let resp_non_admin = app
        .clone()
        .oneshot(req_as(
            "alice",
            "workspace-users",
            "GET",
            "/api/v1/admin/workspaces",
            None,
        ))
        .await
        .unwrap();
    assert_eq!(resp_non_admin.status(), StatusCode::FORBIDDEN);

    // 7. Admin cannot overwrite Flux-managed `debian-desktop` -> 409 Conflict
    let resp_gitops = app
        .clone()
        .oneshot(req_as(
            "root",
            "admins",
            "DELETE",
            "/api/v1/admin/crds/templates/debian-desktop",
            None,
        ))
        .await
        .unwrap();
    assert_eq!(resp_gitops.status(), StatusCode::CONFLICT);

    // Admin CAN delete unmanaged `firefox-ephemeral` -> 204 No Content
    let resp_unmanaged_del = app
        .clone()
        .oneshot(req_as(
            "root",
            "admins",
            "DELETE",
            "/api/v1/admin/crds/templates/firefox-ephemeral",
            None,
        ))
        .await
        .unwrap();
    assert_eq!(resp_unmanaged_del.status(), StatusCode::NO_CONTENT);

    // Admin can force-stop Alice's workspace
    let resp_force = app
        .clone()
        .oneshot(req_as(
            "root",
            "admins",
            "POST",
            &format!("/api/v1/admin/workspaces/{ws_name}/force-stop"),
            None,
        ))
        .await
        .unwrap();
    assert_eq!(resp_force.status(), StatusCode::OK);
    let stopped_ws = read_json(resp_force).await;
    assert_eq!(stopped_ws["spec"]["desiredState"], "Stopped");
}

#[tokio::test]
async fn token_mode_mints_owner_token_in_stream_url() {
    let (app, store) = setup_app().await;

    let mut token_tpl = sample_tpl("selkies-token-ws", false, false);
    token_tpl.spec.selkies.token_mode = true;
    token_tpl.spec.access.allowed_groups = vec!["workspace-users".to_string()];
    store.upsert_template(token_tpl).await.unwrap();

    let resp = app
        .clone()
        .oneshot(req_as(
            "alice",
            "workspace-users",
            "POST",
            "/api/v1/workspaces",
            Some(serde_json::json!({ "templateRef": "selkies-token-ws" })),
        ))
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::CREATED);
    let ws = read_json(resp).await;
    let stream_url = ws["streamUrl"].as_str().unwrap();
    assert!(
        stream_url.contains("#token=own-"),
        "expected owner token fragment in {stream_url}"
    );
}

#[tokio::test]
async fn admin_bypasses_allowed_groups_and_unseen_groups_auto_discover() {
    let (app, _store) = setup_app().await;

    // `grp-keto-admin` can inspect and launch `admin-ops` (even though allowedGroups lists only `admins`).
    let resp = app
        .clone()
        .oneshot(req_as(
            "keto-adm",
            "grp-keto-admin",
            "GET",
            "/api/v1/templates",
            None,
        ))
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let tpls = read_json(resp).await;
    let names: Vec<&str> = tpls
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|t| t["name"].as_str())
        .collect();
    assert!(names.contains(&"admin-ops"), "{names:?}");

    // Unknown `grp-keto-contractor` starts with 0 permissions -> 403 on /api/v1/templates,
    // and is auto-discovered for admins to configure.
    let resp = app
        .clone()
        .oneshot(req_as(
            "contractor",
            "grp-keto-contractor",
            "GET",
            "/api/v1/templates",
            None,
        ))
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::FORBIDDEN);

    let resp = app
        .clone()
        .oneshot(req_as(
            "keto-adm",
            "grp-keto-admin",
            "PUT",
            "/api/v1/rbac/groups/grp-keto-contractor",
            Some(serde_json::json!({
                "description": "Contractors",
                "permissions": ["templates.read", "workspaces.read", "workspaces.launch"]
            })),
        ))
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);

    let resp = app
        .oneshot(req_as(
            "contractor",
            "grp-keto-contractor",
            "GET",
            "/api/v1/templates",
            None,
        ))
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
}

#[tokio::test]
async fn stop_extend_start_and_viewer_token_mode_guards() {
    let (app, _store) = setup_app().await;

    // Launch non-token-mode ephemeral workspace (`firefox-ephemeral`)
    let resp_launch = app
        .clone()
        .oneshot(req_as(
            "alice",
            "workspace-users",
            "POST",
            "/api/v1/workspaces",
            Some(serde_json::json!({ "templateRef": "firefox-ephemeral" })),
        ))
        .await
        .unwrap();
    assert_eq!(resp_launch.status(), StatusCode::CREATED);
    let ws = read_json(resp_launch).await;
    let ws_name = ws["name"].as_str().unwrap().to_string();

    // Viewer share is rejected when selkies.tokenMode is false -> 400 Bad Request
    let resp_viewer = app
        .clone()
        .oneshot(req_as(
            "alice",
            "workspace-users",
            "POST",
            &format!("/api/v1/workspaces/{ws_name}/shares"),
            Some(serde_json::json!({
                "role": "Viewer",
                "expiresInMinutes": 60,
                "allowedUsers": ["bob"]
            })),
        ))
        .await
        .unwrap();
    assert_eq!(resp_viewer.status(), StatusCode::BAD_REQUEST);

    // Stop the workspace
    let resp_stop = app
        .clone()
        .oneshot(req_as(
            "alice",
            "workspace-users",
            "POST",
            &format!("/api/v1/workspaces/{ws_name}/stop"),
            None,
        ))
        .await
        .unwrap();
    assert_eq!(resp_stop.status(), StatusCode::OK);
    let stopped_ws = read_json(resp_stop).await;
    assert_eq!(stopped_ws["spec"]["desiredState"].as_str(), Some("Stopped"));

    // Extend while stopped -> 409 Conflict
    let resp_extend = app
        .clone()
        .oneshot(req_as(
            "alice",
            "workspace-users",
            "POST",
            &format!("/api/v1/workspaces/{ws_name}/extend"),
            None,
        ))
        .await
        .unwrap();
    assert_eq!(resp_extend.status(), StatusCode::CONFLICT);

    // Start resets desiredState back to Running
    let resp_start = app
        .clone()
        .oneshot(req_as(
            "alice",
            "workspace-users",
            "POST",
            &format!("/api/v1/workspaces/{ws_name}/start"),
            None,
        ))
        .await
        .unwrap();
    assert_eq!(resp_start.status(), StatusCode::OK);
    let started_ws = read_json(resp_start).await;
    assert_eq!(started_ws["spec"]["desiredState"].as_str(), Some("Running"));
}

#[tokio::test]
async fn choice_is_kept_and_checked() {
    let (app, store) = setup_app().await;
    let mut tpl = store
        .get_template("firefox-ephemeral")
        .await
        .unwrap()
        .unwrap();
    tpl.spec.choices = serde_json::from_value(serde_json::json!([
        { "id": "one", "name": "One" }, { "id": "two", "name": "Two" }
    ]))
    .unwrap();
    store.upsert_template(tpl).await.unwrap();
    let post = |path: String, body: serde_json::Value| {
        app.clone().oneshot(req_as(
            "alice",
            "workspace-users",
            "POST",
            &path,
            Some(body),
        ))
    };

    let launch = |choice: &str| {
        post(
            "/api/v1/workspaces".into(),
            serde_json::json!({ "templateRef": "firefox-ephemeral", "choice": choice }),
        )
    };
    assert_eq!(
        launch("three").await.unwrap().status(),
        StatusCode::BAD_REQUEST
    );
    let ws = read_json(launch("one").await.unwrap()).await;
    assert_eq!(ws["spec"]["choice"], "one");

    let name = ws["name"].as_str().unwrap().to_string();
    post(
        format!("/api/v1/workspaces/{name}/stop"),
        serde_json::json!({}),
    )
    .await
    .unwrap();
    let start = |body| post(format!("/api/v1/workspaces/{name}/start"), body);
    let bad = start(serde_json::json!({ "choice": "three" }))
        .await
        .unwrap();
    assert_eq!(bad.status(), StatusCode::BAD_REQUEST);
    let again = read_json(start(serde_json::json!({ "choice": "two" })).await.unwrap()).await;
    assert_eq!(again["spec"]["choice"], "two");
}

#[tokio::test]
async fn start_retries_failed_workspace() {
    let (app, store) = setup_app().await;

    let resp_launch = app
        .clone()
        .oneshot(req_as(
            "alice",
            "workspace-users",
            "POST",
            "/api/v1/workspaces",
            Some(serde_json::json!({ "templateRef": "firefox-ephemeral" })),
        ))
        .await
        .unwrap();
    assert_eq!(resp_launch.status(), StatusCode::CREATED);
    let ws = read_json(resp_launch).await;
    let ws_name = ws["name"].as_str().unwrap().to_string();

    // Simulate reconciler marking the workspace Failed while desiredState remains Running.
    let mut raw_ws = store.get_workspace(&ws_name).await.unwrap().unwrap();
    raw_ws.status = Some(keto_core::WorkspaceStatus {
        phase: keto_core::WorkspacePhase::Failed,
        ..Default::default()
    });
    store
        .set_workspace_status(&ws_name, raw_ws.status.unwrap())
        .await
        .unwrap();

    let resp_retry = app
        .oneshot(req_as(
            "alice",
            "workspace-users",
            "POST",
            &format!("/api/v1/workspaces/{ws_name}/start"),
            None,
        ))
        .await
        .unwrap();
    assert_eq!(resp_retry.status(), StatusCode::OK);
    let retried_ws = read_json(resp_retry).await;
    assert_eq!(retried_ws["spec"]["desiredState"].as_str(), Some("Running"));
    assert_eq!(retried_ws["status"]["phase"].as_str(), Some("Pending"));
}

fn req_bearer(
    token: &str,
    method: &str,
    uri: &str,
    body: Option<serde_json::Value>,
) -> Request<Body> {
    let mut builder = Request::builder()
        .method(method)
        .uri(uri)
        .header("Authorization", format!("Bearer {token}"));

    let body = if let Some(json) = body {
        builder = builder.header("Content-Type", "application/json");
        Body::from(serde_json::to_vec(&json).unwrap())
    } else {
        Body::empty()
    };

    let mut req = builder.body(body).unwrap();
    req.extensions_mut()
        .insert(ConnectInfo(SocketAddr::from(([127, 0, 0, 1], 5555))));
    req
}

#[tokio::test]
async fn openapi_endpoint_is_public_and_complete() {
    let (app, _store) = setup_app().await;

    let mut req = Request::builder()
        .method("GET")
        .uri("/api/v1/openapi.json")
        .body(Body::empty())
        .unwrap();
    req.extensions_mut()
        .insert(ConnectInfo(SocketAddr::from(([127, 0, 0, 1], 5555))));

    let resp = app.oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let doc = read_json(resp).await;
    assert_eq!(doc["openapi"].as_str(), Some("3.1.0"));
    assert!(doc["components"]["securitySchemes"]["bearerAuth"].is_object());
    assert!(doc["paths"]["/api/v1/workspaces"].is_object());
    assert!(doc["paths"]["/api/v1/tokens"].is_object());
    assert!(doc["paths"]["/api/v1/templates/{name}"].is_object());
    assert!(doc["paths"]["/api/v1/admin/crds/{kind}/{name}"].is_object());
}

#[tokio::test]
async fn token_lifecycle_scopes_expiration_and_single_getters() {
    let (app, _store, token_store) = setup_app_with_tokens().await;

    // 1. Admin creates an unscoped token -> 201 Created
    let resp_create = app
        .clone()
        .oneshot(req_as(
            "root",
            "admins",
            "POST",
            "/api/v1/tokens",
            Some(serde_json::json!({ "name": "ci-full", "expiresInDays": 30 })),
        ))
        .await
        .unwrap();
    assert_eq!(resp_create.status(), StatusCode::CREATED);
    let created = read_json(resp_create).await;
    let full_secret = created["token"].as_str().unwrap().to_string();
    let full_id = created["record"]["id"].as_str().unwrap().to_string();
    assert!(full_secret.starts_with("kt_"));

    // 2. Listing tokens returns metadata without plaintext secret
    let resp_list = app
        .clone()
        .oneshot(req_as("root", "admins", "GET", "/api/v1/tokens", None))
        .await
        .unwrap();
    assert_eq!(resp_list.status(), StatusCode::OK);
    let list_json = read_json(resp_list).await;
    let tokens = list_json["tokens"].as_array().unwrap();
    assert_eq!(tokens.len(), 1);
    assert_eq!(tokens[0]["id"].as_str(), Some(full_id.as_str()));
    assert!(tokens[0].get("tokenHash").is_none());

    // 3. Full Bearer token can call admin endpoints & single CRD getter
    let resp_cap = app
        .clone()
        .oneshot(req_bearer(
            &full_secret,
            "GET",
            "/api/v1/admin/capacity",
            None,
        ))
        .await
        .unwrap();
    let cap_status = resp_cap.status();
    let cap_body = read_json(resp_cap).await;
    assert_eq!(cap_status, StatusCode::OK, "{cap_body}");

    let resp_crd = app
        .clone()
        .oneshot(req_bearer(
            &full_secret,
            "GET",
            "/api/v1/admin/crds/templates/debian-desktop",
            None,
        ))
        .await
        .unwrap();
    assert_eq!(resp_crd.status(), StatusCode::OK);
    let crd_json = read_json(resp_crd).await;
    assert_eq!(crd_json["name"].as_str(), Some("debian-desktop"));

    let resp_crd_missing = app
        .clone()
        .oneshot(req_bearer(
            &full_secret,
            "GET",
            "/api/v1/admin/crds/templates/does-not-exist",
            None,
        ))
        .await
        .unwrap();
    assert_eq!(resp_crd_missing.status(), StatusCode::NOT_FOUND);

    // 4. API tokens cannot mint other API tokens -> 403 Forbidden
    let resp_nested = app
        .clone()
        .oneshot(req_bearer(
            &full_secret,
            "POST",
            "/api/v1/tokens",
            Some(serde_json::json!({ "name": "nested" })),
        ))
        .await
        .unwrap();
    assert_eq!(resp_nested.status(), StatusCode::FORBIDDEN);

    // 5. Admin creates a scoped token limited to templates.read -> admin role stripped.
    let resp_scoped = app
        .clone()
        .oneshot(req_as(
            "root",
            "admins",
            "POST",
            "/api/v1/tokens",
            Some(serde_json::json!({
                "name": "catalog-reader",
                "scopes": ["templates.read"]
            })),
        ))
        .await
        .unwrap();
    assert_eq!(resp_scoped.status(), StatusCode::CREATED);
    let scoped_secret = read_json(resp_scoped).await["token"]
        .as_str()
        .unwrap()
        .to_string();

    // Scoped token can read the catalog; without templates.manage in scope, template access
    // follows the token owner's groups: admin-ops (group admins) yes, firefox (workspace-users) no.
    assert_eq!(
        app.clone()
            .oneshot(req_bearer(&scoped_secret, "GET", "/api/v1/templates", None))
            .await
            .unwrap()
            .status(),
        StatusCode::OK
    );
    assert_eq!(
        app.clone()
            .oneshot(req_bearer(
                &scoped_secret,
                "GET",
                "/api/v1/templates/firefox-ephemeral",
                None,
            ))
            .await
            .unwrap()
            .status(),
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        app.clone()
            .oneshot(req_bearer(
                &scoped_secret,
                "GET",
                "/api/v1/templates/admin-ops",
                None,
            ))
            .await
            .unwrap()
            .status(),
        StatusCode::OK
    );
    // Scoped token is blocked from admin capacity and workspaces
    assert_eq!(
        app.clone()
            .oneshot(req_bearer(
                &scoped_secret,
                "GET",
                "/api/v1/admin/capacity",
                None
            ))
            .await
            .unwrap()
            .status(),
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        app.clone()
            .oneshot(req_bearer(
                &scoped_secret,
                "GET",
                "/api/v1/workspaces",
                None
            ))
            .await
            .unwrap()
            .status(),
        StatusCode::FORBIDDEN
    );

    // 6. Validation guards for Alice (non-admin): escalation 403, unknown scope 422, bad days 422
    assert_eq!(
        app.clone()
            .oneshot(req_as(
                "alice",
                "workspace-users",
                "POST",
                "/api/v1/tokens",
                Some(serde_json::json!({
                    "name": "esc",
                    "scopes": ["workspaces.manage"]
                })),
            ))
            .await
            .unwrap()
            .status(),
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        app.clone()
            .oneshot(req_as(
                "alice",
                "workspace-users",
                "POST",
                "/api/v1/tokens",
                Some(serde_json::json!({
                    "name": "bad-scope",
                    "scopes": ["bogus.perm"]
                })),
            ))
            .await
            .unwrap()
            .status(),
        StatusCode::UNPROCESSABLE_ENTITY
    );
    assert_eq!(
        app.clone()
            .oneshot(req_as(
                "alice",
                "workspace-users",
                "POST",
                "/api/v1/tokens",
                Some(serde_json::json!({
                    "name": "bad-days",
                    "expiresInDays": 0
                })),
            ))
            .await
            .unwrap()
            .status(),
        StatusCode::UNPROCESSABLE_ENTITY
    );

    // 7. Revoking a token immediately returns 204 and causes subsequent Bearer requests -> 401
    assert_eq!(
        app.clone()
            .oneshot(req_as(
                "root",
                "admins",
                "DELETE",
                &format!("/api/v1/tokens/{full_id}"),
                None,
            ))
            .await
            .unwrap()
            .status(),
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        app.clone()
            .oneshot(req_bearer(
                &full_secret,
                "GET",
                "/api/v1/admin/capacity",
                None
            ))
            .await
            .unwrap()
            .status(),
        StatusCode::UNAUTHORIZED
    );

    // 8. Expired token is rejected with 401 Unauthorized
    let expired_secret = "kt_expired_test_token_value";
    token_store.insert_spec(ApiTokenSpec {
        id: uuid::Uuid::new_v4().to_string(),
        subject: "uid-alice".to_string(),
        username: "alice".to_string(),
        display_name: None,
        groups: vec!["workspace-users".to_string()],
        name: "expired".to_string(),
        token_prefix: "kt_expired".to_string(),
        token_hash: hash_api_token(expired_secret),
        scopes: None,
        expires_at: Some(chrono::Utc::now() - chrono::Duration::minutes(5)),
        created_at: chrono::Utc::now() - chrono::Duration::days(1),
        last_used_at: None,
    });
    assert_eq!(
        app.oneshot(req_bearer(expired_secret, "GET", "/api/v1/templates", None))
            .await
            .unwrap()
            .status(),
        StatusCode::UNAUTHORIZED
    );
}

#[tokio::test]
async fn default_deny_template_access_grants_only_assigned_apps_and_desktops() {
    let (app, store, _tokens) = setup_app_with_tokens().await;
    // Template with no allowedGroups/allowedUsers must deny by default.
    store
        .upsert_template(sample_tpl("locked-app", false, false))
        .await
        .unwrap();

    // Unlisted user 'frank' gets 403 by default before any grants exist.
    let mut denied_req = Request::builder()
        .method("GET")
        .uri("/api/v1/templates")
        .header("X-authentik-username", "frank")
        .header("X-authentik-uid", "uid-frank")
        .header("X-authentik-groups", "friends")
        .body(Body::empty())
        .unwrap();
    denied_req
        .extensions_mut()
        .insert(ConnectInfo(SocketAddr::from(([127, 0, 0, 1], 40000))));
    let denied = app.clone().oneshot(denied_req).await.unwrap();
    assert_eq!(denied.status(), StatusCode::FORBIDDEN);

    // Admin grants group 'friends' access to 'locked-app' and individual user 'gina' access to 'firefox-ephemeral'.
    let mut save_req = Request::builder()
        .method("PUT")
        .uri("/api/v1/admin/template-access")
        .header("X-authentik-username", "root")
        .header("X-authentik-uid", "uid-root")
        .header("X-authentik-groups", "admins")
        .header("content-type", "application/json")
        .body(Body::from(
            serde_json::json!({
                "groups": [
                    {
                        "name": "friends",
                        "description": "Friends group",
                        "members": [],
                        "templates": ["locked-app"]
                    }
                ],
                "users": [
                    {
                        "username": "gina",
                        "templates": ["firefox-ephemeral"]
                    }
                ]
            })
            .to_string(),
        ))
        .unwrap();
    save_req
        .extensions_mut()
        .insert(ConnectInfo(SocketAddr::from(([127, 0, 0, 1], 40001))));
    let saved = app.clone().oneshot(save_req).await.unwrap();
    assert_eq!(saved.status(), StatusCode::OK);

    // 'frank' (in group 'friends') now sees ONLY 'locked-app'.
    let mut frank_req = Request::builder()
        .method("GET")
        .uri("/api/v1/templates")
        .header("X-authentik-username", "frank")
        .header("X-authentik-uid", "uid-frank")
        .header("X-authentik-groups", "friends")
        .body(Body::empty())
        .unwrap();
    frank_req
        .extensions_mut()
        .insert(ConnectInfo(SocketAddr::from(([127, 0, 0, 1], 40002))));
    let frank_res = app.clone().oneshot(frank_req).await.unwrap();
    assert_eq!(frank_res.status(), StatusCode::OK);
    let frank_val = read_json(frank_res).await;
    let frank_list = frank_val.as_array().unwrap();
    assert_eq!(frank_list.len(), 1);
    assert_eq!(frank_list[0]["name"], "locked-app");

    // 'gina' (direct user grant) sees ONLY 'firefox-ephemeral', and cannot launch 'locked-app'.
    let mut gina_launch = Request::builder()
        .method("POST")
        .uri("/api/v1/workspaces")
        .header("X-authentik-username", "gina")
        .header("X-authentik-uid", "uid-gina")
        .header("X-authentik-groups", "")
        .header("content-type", "application/json")
        .body(Body::from(
            serde_json::json!({ "templateRef": "locked-app" }).to_string(),
        ))
        .unwrap();
    gina_launch
        .extensions_mut()
        .insert(ConnectInfo(SocketAddr::from(([127, 0, 0, 1], 40003))));
    let gina_denied = app.oneshot(gina_launch).await.unwrap();
    assert_eq!(gina_denied.status(), StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn launching_again_reuses_a_failed_persistent_workspace() {
    let (app, store) = setup_app().await;
    let launch = || {
        req_as(
            "alice",
            "workspace-users",
            "POST",
            "/api/v1/workspaces",
            Some(serde_json::json!({ "templateRef": "debian-desktop" })),
        )
    };
    let first = read_json(app.clone().oneshot(launch()).await.unwrap()).await;
    let name = first["name"].as_str().unwrap();
    store
        .set_workspace_status(
            name,
            keto_core::WorkspaceStatus {
                phase: keto_core::WorkspacePhase::Failed,
                ..Default::default()
            },
        )
        .await
        .unwrap();

    let again = app.clone().oneshot(launch()).await.unwrap();
    assert_eq!(again.status(), StatusCode::OK);
    let again = read_json(again).await;
    assert_eq!(again["name"], first["name"]);
    assert_eq!(again["status"]["phase"], "Pending");
    assert_eq!(store.list_workspaces().await.unwrap().len(), 1);
}

#[tokio::test]
async fn similar_usernames_do_not_share_a_volume() {
    let (app, store) = setup_app().await;
    for user in ["anna.b", "anna-b"] {
        let resp = app
            .clone()
            .oneshot(req_as(
                user,
                "workspace-users",
                "POST",
                "/api/v1/workspaces",
                Some(serde_json::json!({ "templateRef": "debian-desktop" })),
            ))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::CREATED);
    }
    let volumes: std::collections::BTreeSet<_> = store
        .list_workspaces()
        .await
        .unwrap()
        .into_iter()
        .map(|w| w.spec.pvc_name.unwrap())
        .collect();
    assert_eq!(volumes.len(), 2, "{volumes:?}");
}

#[tokio::test]
async fn preferences_belong_to_one_person() {
    let (app, _store) = setup_app().await;
    let path = "/api/v1/preferences";
    let call = |user: &'static str, method: &'static str, body| {
        let request = req_as(user, "workspace-users", method, path, body);
        app.clone().oneshot(request)
    };
    let hidden = serde_json::json!({ "hideControls": true, "showStats": true });
    let shown = serde_json::json!({ "hideControls": false, "showStats": false });

    let first = call("alice", "GET", None).await.unwrap();
    assert_eq!(read_json(first).await, shown);
    let saved = call("alice", "PUT", Some(hidden.clone())).await.unwrap();
    assert_eq!(saved.status(), StatusCode::OK);
    let own = call("alice", "GET", None).await.unwrap();
    assert_eq!(read_json(own).await, hidden);
    let other = call("bob", "GET", None).await.unwrap();
    assert_eq!(read_json(other).await, shown);

    let mut nobody = Request::builder().uri(path).body(Body::empty()).unwrap();
    nobody
        .extensions_mut()
        .insert(ConnectInfo(SocketAddr::from(([127, 0, 0, 1], 5555))));
    let refused = app.clone().oneshot(nobody).await.unwrap();
    assert_eq!(refused.status(), StatusCode::UNAUTHORIZED);
}

/// A request with the session cookie a guest got.
fn req_guest(
    method: &str,
    uri: &str,
    cookie: &str,
    body: Option<serde_json::Value>,
) -> Request<Body> {
    let mut req = Request::builder().method(method).uri(uri);
    if !cookie.is_empty() {
        req = req.header("cookie", cookie);
    }
    let mut req = match body {
        Some(json) => req
            .header("content-type", "application/json")
            .body(Body::from(json.to_string())),
        None => req.body(Body::empty()),
    }
    .unwrap();
    // Not the trusted proxy: the guest is known by the cookie alone
    req.extensions_mut()
        .insert(ConnectInfo(SocketAddr::from(([10, 1, 2, 3], 4000))));
    req
}

async fn join(app: &axum::Router, id: &str, name: &str) -> String {
    let uri = format!("/api/v1/invites/{id}/join");
    let body = serde_json::json!({ "name": name });
    let resp = app
        .clone()
        .oneshot(req_guest("POST", &uri, "", Some(body)))
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::NO_CONTENT);
    let cookie = resp.headers()["set-cookie"].to_str().unwrap();
    cookie.split(';').next().unwrap().to_string()
}

async fn invite(app: &axum::Router, places: u32) -> String {
    let body = serde_json::json!({
        "templateRef": "debian-desktop", "maxGuests": places,
        "expiresAt": chrono::Utc::now() + chrono::Duration::hours(2),
    });
    let resp = app
        .clone()
        .oneshot(req_as(
            "alice",
            "workspace-users",
            "POST",
            "/api/v1/invites",
            Some(body),
        ))
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::CREATED);
    let made = read_json(resp).await;
    let id = made["id"].as_str().unwrap().to_string();
    assert!(
        made["url"]
            .as_str()
            .unwrap()
            .ends_with(&format!("/invite/{id}"))
    );
    id
}

async fn open_for_guests(store: &InMemoryControlPlaneStore) {
    let mut tpl = store.get_template("debian-desktop").await.unwrap().unwrap();
    tpl.spec.access.guest_invites = true;
    store.upsert_template(tpl).await.unwrap();
}

#[tokio::test]
async fn a_guest_runs_the_one_app_of_the_invitation() {
    let (app, store) = setup_app().await;
    let send = |req| app.clone().oneshot(req);
    let launch = || Some(serde_json::json!({ "templateRef": "debian-desktop" }));

    // Off until the template allows it, and only for who may use the template
    let ask = || {
        Some(
            serde_json::json!({ "templateRef": "debian-desktop", "maxGuests": 1,
            "expiresAt": chrono::Utc::now() + chrono::Duration::hours(2) }),
        )
    };
    let resp = send(req_as(
        "alice",
        "workspace-users",
        "POST",
        "/api/v1/invites",
        ask(),
    ))
    .await
    .unwrap();
    assert_eq!(resp.status(), StatusCode::FORBIDDEN);
    open_for_guests(&store).await;
    let resp = send(req_as(
        "mallory",
        "strangers",
        "POST",
        "/api/v1/invites",
        ask(),
    ))
    .await
    .unwrap();
    assert_eq!(resp.status(), StatusCode::FORBIDDEN);

    let id = invite(&app, 1).await;
    let resp = send(req_guest("GET", &format!("/api/v1/invites/{id}"), "", None))
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    assert_eq!(read_json(resp).await["host"], "alice");

    let guest = join(&app, &id, "Alice").await;
    let resp = send(req_guest("GET", "/api/v1/templates", &guest, None))
        .await
        .unwrap();
    let seen = read_json(resp).await;
    assert_eq!(seen.as_array().unwrap().len(), 1);
    assert_eq!(seen[0]["name"], "debian-desktop");
    assert_eq!(
        seen[0]["spec"]["access"]["allowedGroups"],
        serde_json::json!([])
    );

    // Another app stays closed
    let other = Some(serde_json::json!({ "templateRef": "firefox-ephemeral" }));
    let resp = send(req_guest("POST", "/api/v1/workspaces", &guest, other))
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::FORBIDDEN);

    let resp = send(req_guest("POST", "/api/v1/workspaces", &guest, launch()))
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::CREATED);
    let ws = read_json(resp).await;
    let name = ws["name"].as_str().unwrap().to_string();
    assert_eq!(ws["spec"]["ephemeral"], true);
    assert_eq!(ws["spec"]["owner"]["username"], "Alice (guest)");
    assert_eq!(ws["spec"]["guest"]["invite"], id.as_str());
    assert!(ws["spec"]["pvcName"].is_null());

    // One place: the next one has to wait, the first one gets the same session again
    let second = join(&app, &id, "Bob").await;
    let resp = send(req_guest("POST", "/api/v1/workspaces", &second, launch()))
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::CONFLICT);
    let resp = send(req_guest(
        "GET",
        &format!("/api/v1/workspaces/{name}"),
        &second,
        None,
    ))
    .await
    .unwrap();
    assert_eq!(resp.status(), StatusCode::FORBIDDEN);
    let resp = send(req_guest("POST", "/api/v1/workspaces", &guest, launch()))
        .await
        .unwrap();
    assert_eq!(read_json(resp).await["name"], name.as_str());

    let resp = send(req_as(
        "alice",
        "workspace-users",
        "GET",
        "/api/v1/invites",
        None,
    ))
    .await
    .unwrap();
    assert_eq!(
        read_json(resp).await[0]["guests"],
        serde_json::json!(["Alice"])
    );

    // Nobody else ends it, the host does, and the session goes with it
    let uri = format!("/api/v1/invites/{id}");
    let resp = send(req_as("mallory", "workspace-users", "DELETE", &uri, None))
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::NOT_FOUND);
    let resp = send(req_as("alice", "workspace-users", "DELETE", &uri, None))
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::NO_CONTENT);
    assert!(store.get_workspace(&name).await.unwrap().is_none());
    let resp = send(req_guest("POST", "/api/v1/workspaces", &guest, launch()))
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::NOT_FOUND);
    let resp = send(req_guest("GET", "/api/v1/workspaces", &guest, None))
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn a_guest_stays_out_of_everything_else() {
    let (app, store) = setup_app().await;
    open_for_guests(&store).await;
    let send = |req| app.clone().oneshot(req);
    let id = invite(&app, 3).await;
    let guest = join(&app, &id, "Eve").await;

    // A share for everyone with the link means everyone with an account
    let body = Some(serde_json::json!({ "templateRef": "debian-desktop" }));
    let resp = send(req_as(
        "alice",
        "workspace-users",
        "POST",
        "/api/v1/workspaces",
        body.clone(),
    ))
    .await
    .unwrap();
    let hers = read_json(resp).await["name"].as_str().unwrap().to_string();
    let share = Some(serde_json::json!({ "role": "Controller" }));
    let resp = send(req_as(
        "alice",
        "workspace-users",
        "POST",
        &format!("/api/v1/workspaces/{hers}/shares"),
        share.clone(),
    ))
    .await
    .unwrap();
    let share_id = read_json(resp).await["grant"]["id"]
        .as_str()
        .unwrap()
        .to_string();
    let resp = send(req_guest(
        "GET",
        &format!("/api/v1/workspaces/{hers}?share={share_id}"),
        &guest,
        None,
    ))
    .await
    .unwrap();
    assert_eq!(resp.status(), StatusCode::FORBIDDEN);

    let resp = send(req_guest("POST", "/api/v1/workspaces", &guest, body))
        .await
        .unwrap();
    let own = read_json(resp).await["name"].as_str().unwrap().to_string();
    let invitation = Some(
        serde_json::json!({ "templateRef": "debian-desktop", "maxGuests": 1,
        "expiresAt": chrono::Utc::now() + chrono::Duration::hours(1) }),
    );
    for (method, uri, body) in [
        (
            "GET",
            format!("/api/v1/workspaces/{own}/shares/people"),
            None,
        ),
        ("POST", format!("/api/v1/workspaces/{own}/shares"), share),
        ("GET", "/api/v1/invites".to_string(), None),
        ("POST", "/api/v1/invites".to_string(), invitation),
        ("DELETE", format!("/api/v1/invites/{id}"), None),
        ("GET", "/api/v1/tokens".to_string(), None),
        ("GET", "/api/v1/admin/workspaces".to_string(), None),
        ("GET", "/api/v1/admin/capacity".to_string(), None),
        ("GET", "/api/v1/rbac/groups".to_string(), None),
        ("GET", "/api/v1/rbac/directory".to_string(), None),
    ] {
        let resp = send(req_guest(method, &uri, &guest, body)).await.unwrap();
        assert_eq!(resp.status(), StatusCode::FORBIDDEN, "{method} {uri}");
    }

    for name in [
        "",
        "  ",
        "a\u{202e}b",
        "admin (guest)",
        "a name that is much too long for this",
    ] {
        let body = Some(serde_json::json!({ "name": name }));
        let resp = send(req_guest(
            "POST",
            &format!("/api/v1/invites/{id}/join"),
            "",
            body,
        ))
        .await
        .unwrap();
        assert_eq!(resp.status(), StatusCode::BAD_REQUEST, "{name:?}");
    }
    for bad in [
        "inv-00000000000000000000000000000000",
        "inv-",
        "..%2Fworkspaces",
    ] {
        let resp = send(req_guest(
            "GET",
            &format!("/api/v1/invites/{bad}"),
            "",
            None,
        ))
        .await
        .unwrap();
        assert_eq!(resp.status(), StatusCode::NOT_FOUND, "{bad}");
    }

    // The template closes again: the link is dead at once
    let mut tpl = store.get_template("debian-desktop").await.unwrap().unwrap();
    tpl.spec.access.guest_invites = false;
    store.upsert_template(tpl).await.unwrap();
    let resp = send(req_guest("GET", &format!("/api/v1/invites/{id}"), "", None))
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn trying_again_does_not_get_a_guest_past_the_places() {
    let (app, store) = setup_app().await;
    open_for_guests(&store).await;
    let send = |req| app.clone().oneshot(req);
    let launch = || Some(serde_json::json!({ "templateRef": "debian-desktop" }));
    let id = invite(&app, 1).await;
    let (first, second) = (join(&app, &id, "Ann").await, join(&app, &id, "Bob").await);

    let resp = send(req_guest("POST", "/api/v1/workspaces", &first, launch()))
        .await
        .unwrap();
    let name = read_json(resp).await["name"].as_str().unwrap().to_string();
    let failed = keto_core::WorkspaceStatus {
        phase: keto_core::WorkspacePhase::Failed,
        ..Default::default()
    };
    store.set_workspace_status(&name, failed).await.unwrap();

    // The failed one frees its place, so the first guest has to wait now
    let resp = send(req_guest("POST", "/api/v1/workspaces", &second, launch()))
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::CREATED);
    let again = format!("/api/v1/workspaces/{name}/start");
    let resp = send(req_guest("POST", &again, &first, None)).await.unwrap();
    assert_eq!(resp.status(), StatusCode::CONFLICT);
}
