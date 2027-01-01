use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::Duration;

use chrono::{DateTime, Utc};
use futures::StreamExt;
use k8s_openapi::api::apps::v1::DaemonSet;
use k8s_openapi::api::core::v1::{Event as K8sEvent, PersistentVolumeClaim, Pod, Secret, Service};
use k8s_openapi::api::networking::v1::NetworkPolicy;
use k8s_openapi::apimachinery::pkg::apis::meta::v1::ObjectMeta;
use keto_core::{
    ANNOTATION_RESET_PVC, COMPONENT_PREPULL, Config, DesiredState, FINALIZER_WORKSPACE,
    LABEL_K8S_COMPONENT, LABEL_OWNER_UID, LABEL_WORKSPACE, LABEL_WORKSPACE_NAMESPACE,
    NetworkPolicyMode, PREPULL_DAEMONSET_NAME, PersistenceMode, Workspace, WorkspaceEvent,
    WorkspaceNetworkPolicy, WorkspaceNetworkPolicySpec, WorkspacePhase, WorkspaceStatus,
    WorkspaceTemplate, default_blocked_cidrs, sanitize_k8s_name,
};
use kronos_http::CancellationToken;
use kube::api::{Api, DeleteParams, ListParams, Patch, PatchParams, PostParams};
use kube::runtime::controller::{Action, Controller};
use kube::runtime::finalizer::{Event as FinalizerEvent, finalizer};
use kube::runtime::reflector::{ObjectRef, Store};
use kube::runtime::watcher;
use kube::{Client, ResourceExt};
use thiserror::Error;
use tracing::{error, info, warn};

use crate::leader::{renew_leader_loop, resolve_holder_identity, wait_until_leader};
use crate::lifecycle::{
    derive_phase_and_reason, evaluate_timeouts, jiff_to_chrono, ready_condition,
};
use crate::metrics::{
    record_cold_start_seconds, record_reconcile, record_reconcile_error,
    set_active_workspaces_count,
};
use crate::resources::{
    build_network_policy, build_pod, build_prepull_daemonsets, build_pvc, build_service,
    build_session_secret, generate_session_secret, pvc_name_for, secret_name_for,
};

#[derive(Debug, Error)]
pub enum ReconcileError {
    #[error("kubernetes API error: {0}")]
    Kube(#[from] kube::Error),
    #[error("workspace object has no name")]
    MissingName,
    #[error("volume '{0}' belongs to someone else")]
    VolumeOwner(String),
}

/// Whether a volume may be mounted for `ws`. Volumes made by hand carry no owner.
fn same_owner(pvc: &PersistentVolumeClaim, ws: &Workspace) -> bool {
    pvc.metadata
        .labels
        .as_ref()
        .and_then(|labels| labels.get(LABEL_OWNER_UID))
        .is_none_or(|uid| *uid == sanitize_k8s_name(&ws.spec.owner.uid))
}

#[derive(Clone)]
struct Context {
    client: Client,
    config: Arc<Config>,
    ws_store: Option<Store<Workspace>>,
}

/// Runs the workspace and template-prepuller Kubernetes controllers with optional
/// Lease-based leader election and graceful shutdown.
pub async fn run_operator(
    client: Client,
    config: Arc<Config>,
    shutdown: CancellationToken,
) -> anyhow::Result<()> {
    let ns = &config.kubernetes;
    let op = &config.operator;
    let leader_identity = resolve_holder_identity(&op.leader_election);
    if op.leader_election.enabled {
        let acquired = wait_until_leader(
            &client,
            &ns.system_namespace,
            &op.leader_election,
            &leader_identity,
            &shutdown,
        )
        .await;
        if !acquired {
            return Ok(());
        }
    }

    if let Err(err) = seed_default_network_policies(&client, &ns.system_namespace).await {
        warn!(error = %err, "failed to seed default WorkspaceNetworkPolicy CRs");
    }

    let ws_api: Api<Workspace> = Api::namespaced(client.clone(), &ns.system_namespace);
    let pod_api: Api<Pod> = Api::namespaced(client.clone(), &ns.workspaces_namespace);
    let tpl_api: Api<WorkspaceTemplate> = Api::namespaced(client.clone(), &ns.system_namespace);

    let ws_controller = Controller::new(ws_api, watcher::Config::default()).watches(
        pod_api,
        watcher::Config::default().labels(LABEL_WORKSPACE),
        |pod| {
            let labels = pod.labels();
            let ws_name = labels.get(LABEL_WORKSPACE)?;
            let ws_ns = labels.get(LABEL_WORKSPACE_NAMESPACE)?;
            Some(ObjectRef::new(ws_name).within(ws_ns))
        },
    );

    let ws_store = ws_controller.store();
    let ctx = Arc::new(Context {
        client: client.clone(),
        config: Arc::clone(&config),
        ws_store: Some(ws_store),
    });

    let ws_shutdown = shutdown.clone();
    let ws_future = ws_controller
        .graceful_shutdown_on(ws_shutdown.cancelled_owned())
        .run(reconcile_workspace, error_policy_workspace, ctx.clone())
        .for_each(|res| async move {
            if let Err(err) = res {
                error!(error = %err, "workspace controller stream error");
            }
        });

    let prepull_ctx = Arc::new(Context {
        client: client.clone(),
        config: Arc::clone(&config),
        ws_store: None,
    });

    let prepull_shutdown = shutdown.clone();
    let prepull_enabled = op.prepull_enabled;
    let prepull_future = async move {
        if prepull_enabled {
            Controller::new(tpl_api, watcher::Config::default())
                .graceful_shutdown_on(prepull_shutdown.cancelled_owned())
                .run(reconcile_prepull, error_policy_prepull, prepull_ctx)
                .for_each(|res| async move {
                    if let Err(err) = res {
                        error!(error = %err, "prepull controller stream error");
                    }
                })
                .await;
        } else {
            prepull_shutdown.cancelled().await;
        }
    };

    if op.leader_election.enabled {
        let renew_future = renew_leader_loop(
            client,
            ns.system_namespace.clone(),
            op.leader_election.clone(),
            leader_identity,
            shutdown.clone(),
        );
        tokio::select! {
            () = ws_future => {}
            () = prepull_future => {}
            () = renew_future => {
                warn!("leader election loop ended; stopping controllers");
            }
        }
    } else {
        tokio::join!(ws_future, prepull_future);
    }

    Ok(())
}

/// Copies registry pull secrets that templates name from the system namespace into the
/// workspaces namespace, so a private desktop image pulls without a second secret to manage.
/// A secret already in the workspaces namespace is kept as it is; failures only log, the Pod
/// then reports the pull error itself.
async fn mirror_pull_secrets(client: &Client, sys_ns: &str, ws_ns: &str, names: &[String]) {
    if names.is_empty() || sys_ns == ws_ns {
        return;
    }
    let src: Api<Secret> = Api::namespaced(client.clone(), sys_ns);
    let dst: Api<Secret> = Api::namespaced(client.clone(), ws_ns);
    for name in names {
        match dst.get_opt(name).await {
            Ok(Some(_)) => continue,
            Ok(None) => {}
            Err(err) => {
                warn!(secret = %name, error = %err, "cannot read pull secret in workspaces namespace");
                continue;
            }
        }
        let original = match src.get_opt(name).await {
            Ok(Some(s)) => s,
            Ok(None) => {
                warn!(secret = %name, "pull secret named by a template does not exist");
                continue;
            }
            Err(err) => {
                warn!(secret = %name, error = %err, "cannot read pull secret");
                continue;
            }
        };
        let copy = Secret {
            metadata: ObjectMeta {
                name: Some(name.clone()),
                namespace: Some(ws_ns.to_string()),
                labels: Some(BTreeMap::from([(
                    "app.kubernetes.io/managed-by".to_string(),
                    "keto-operator".to_string(),
                )])),
                ..Default::default()
            },
            type_: original.type_,
            data: original.data,
            ..Default::default()
        };
        match dst.create(&PostParams::default(), &copy).await {
            Ok(_) => info!(secret = %name, "copied pull secret into workspaces namespace"),
            Err(kube::Error::Api(ae)) if ae.code == 409 => {}
            Err(err) => warn!(secret = %name, error = %err, "cannot copy pull secret"),
        }
    }
}

async fn seed_default_network_policies(
    client: &Client,
    system_namespace: &str,
) -> Result<(), kube::Error> {
    let api: Api<WorkspaceNetworkPolicy> = Api::namespaced(client.clone(), system_namespace);
    let defaults = [
        WorkspaceNetworkPolicy {
            metadata: ObjectMeta {
                name: Some("internet-only".to_string()),
                namespace: Some(system_namespace.to_string()),
                ..Default::default()
            },
            spec: WorkspaceNetworkPolicySpec {
                mode: NetworkPolicyMode::InternetOnly,
                allow_dns: true,
                blocked_cidrs: default_blocked_cidrs(),
                allowed_egress: Vec::new(),
                allow_internet_in_custom_mode: true,
            },
        },
        WorkspaceNetworkPolicy {
            metadata: ObjectMeta {
                name: Some("airgapped".to_string()),
                namespace: Some(system_namespace.to_string()),
                ..Default::default()
            },
            spec: WorkspaceNetworkPolicySpec {
                mode: NetworkPolicyMode::Airgapped,
                allow_dns: false,
                blocked_cidrs: default_blocked_cidrs(),
                allowed_egress: Vec::new(),
                allow_internet_in_custom_mode: false,
            },
        },
    ];

    for policy in defaults {
        let name = policy.metadata.name.as_deref().unwrap_or_default();
        if api.get_opt(name).await?.is_none() {
            match api.create(&PostParams::default(), &policy).await {
                Ok(_) => info!(
                    network_policy = name,
                    "seeded default WorkspaceNetworkPolicy"
                ),
                Err(kube::Error::Api(ae)) if ae.code == 409 => {}
                Err(err) => return Err(err),
            }
        }
    }
    Ok(())
}

async fn reconcile_workspace(
    ws: Arc<Workspace>,
    ctx: Arc<Context>,
) -> Result<Action, kube::runtime::finalizer::Error<ReconcileError>> {
    record_reconcile("Workspace");
    let ws_api: Api<Workspace> =
        Api::namespaced(ctx.client.clone(), &ctx.config.kubernetes.system_namespace);

    finalizer(&ws_api, FINALIZER_WORKSPACE, ws, |event| async move {
        match event {
            FinalizerEvent::Apply(ws) => apply_workspace(ws, &ctx).await,
            FinalizerEvent::Cleanup(ws) => cleanup_workspace(ws, &ctx).await,
        }
    })
    .await
}

fn update_active_gauge(store: Option<&Store<Workspace>>, exclude_name: Option<&str>) {
    let Some(store) = store else {
        return;
    };
    let active_count = store
        .state()
        .iter()
        .filter(|w| {
            if let Some(ex) = exclude_name
                && w.metadata.name.as_deref() == Some(ex)
            {
                return false;
            }
            w.status.as_ref().is_some_and(|s| {
                matches!(
                    s.phase,
                    WorkspacePhase::Pending
                        | WorkspacePhase::PullingImage
                        | WorkspacePhase::Starting
                        | WorkspacePhase::Ready
                )
            })
        })
        .count();
    set_active_workspaces_count(active_count);
}

async fn apply_workspace(ws: Arc<Workspace>, ctx: &Context) -> Result<Action, ReconcileError> {
    let ws_name = ws
        .metadata
        .name
        .as_deref()
        .ok_or(ReconcileError::MissingName)?;
    let sys_ns = &ctx.config.kubernetes.system_namespace;
    let ws_ns = &ctx.config.kubernetes.workspaces_namespace;
    let now = Utc::now();

    update_active_gauge(ctx.ws_store.as_ref(), None);

    let ws_api: Api<Workspace> = Api::namespaced(ctx.client.clone(), sys_ns);
    let tpl_api: Api<WorkspaceTemplate> = Api::namespaced(ctx.client.clone(), sys_ns);
    let netpol_crd_api: Api<WorkspaceNetworkPolicy> = Api::namespaced(ctx.client.clone(), sys_ns);

    let pod_api: Api<Pod> = Api::namespaced(ctx.client.clone(), ws_ns);
    let svc_api: Api<Service> = Api::namespaced(ctx.client.clone(), ws_ns);
    let sec_api: Api<Secret> = Api::namespaced(ctx.client.clone(), ws_ns);
    let pvc_api: Api<PersistentVolumeClaim> = Api::namespaced(ctx.client.clone(), ws_ns);
    let np_api: Api<NetworkPolicy> = Api::namespaced(ctx.client.clone(), ws_ns);

    let prev_status = ws.status.clone().unwrap_or_default();

    if ws.spec.guest_expired(now) {
        delete_if_exists(&ws_api, ws_name).await?;
        info!(
            workspace = ws_name,
            "the invitation of this guest has ended"
        );
        return Ok(Action::await_change());
    }

    // Handle PVC reset annotation safely: stop Pod first, wipe PVC, clear annotation & reset status.
    let reset_requested = ws
        .metadata
        .annotations
        .as_ref()
        .and_then(|a| a.get(ANNOTATION_RESET_PVC))
        .is_some_and(|v| v == "true");

    if reset_requested {
        if pod_api.get_opt(ws_name).await?.is_some() {
            delete_if_exists(&pod_api, ws_name).await?;
            return Ok(Action::requeue(Duration::from_secs(2)));
        }
        let pvc_name = pvc_name_for(&ws);
        if !ws.spec.ephemeral && pvc_api.get_opt(&pvc_name).await?.is_some() {
            delete_if_exists(&pvc_api, &pvc_name).await?;
            return Ok(Action::requeue(Duration::from_secs(2)));
        }
        let patch = serde_json::json!({
            "metadata": {
                "annotations": {
                    ANNOTATION_RESET_PVC: null
                }
            }
        });
        let reset_ws = ws_api
            .patch(ws_name, &PatchParams::default(), &Patch::Merge(&patch))
            .await?;
        let reset_status = WorkspaceStatus {
            phase: WorkspacePhase::Pending,
            pod_name: None,
            service_name: None,
            secret_name: None,
            node_name: None,
            active_connections: 0,
            proxy_connections: BTreeMap::new(),
            last_activity_at: None,
            idle_shutdown_at: None,
            started_at: None,
            ready_at: None,
            observed_generation: ws.metadata.generation,
            conditions: vec![ready_condition(
                WorkspacePhase::Pending,
                "PvcReset",
                "Persistent storage reset; recreating workspace",
                now,
                ws.status.as_ref(),
            )],
            recent_events: Vec::new(),
        };
        patch_workspace_status_if_changed(
            &ws_api,
            ws_name,
            reset_ws.metadata.resource_version.as_deref(),
            &prev_status,
            reset_status,
        )
        .await?;
        info!(workspace = ws_name, pvc = %pvc_name, "persistent workspace PVC reset completed");
        return Ok(Action::requeue(Duration::from_secs(1)));
    }

    if ws.spec.desired_state == DesiredState::Stopped {
        delete_ephemeral_runtime_objects(&pod_api, &svc_api, &np_api, &sec_api, ws_name).await?;
        let pod_still_exists = pod_api.get_opt(ws_name).await?.is_some();
        let phase = if pod_still_exists {
            WorkspacePhase::Stopping
        } else {
            WorkspacePhase::Stopped
        };
        let next_status = WorkspaceStatus {
            phase,
            pod_name: if pod_still_exists {
                prev_status.pod_name.clone()
            } else {
                None
            },
            service_name: None,
            secret_name: None,
            node_name: None,
            active_connections: 0,
            proxy_connections: BTreeMap::new(),
            last_activity_at: None,
            idle_shutdown_at: None,
            started_at: None,
            ready_at: None,
            observed_generation: ws.metadata.generation,
            conditions: vec![ready_condition(
                phase,
                "WorkspaceStopped",
                if pod_still_exists {
                    "Stopping workspace Pod"
                } else {
                    "Workspace is stopped"
                },
                now,
                ws.status.as_ref(),
            )],
            recent_events: prev_status.recent_events.clone(),
        };
        patch_workspace_status_if_changed(
            &ws_api,
            ws_name,
            ws.metadata.resource_version.as_deref(),
            &prev_status,
            next_status,
        )
        .await?;
        if !pod_still_exists && ws.spec.ephemeral {
            delete_if_exists(&ws_api, ws_name).await?;
            info!(
                workspace = ws_name,
                "deleted stopped ephemeral workspace CRD"
            );
            return Ok(Action::await_change());
        }
        return Ok(if pod_still_exists {
            Action::requeue(Duration::from_secs(3))
        } else {
            Action::await_change()
        });
    }

    // Short-circuit terminal Failed workspaces so runtime objects are not recreated in a loop
    // and detailed failure conditions (e.g., StartupTimeout, ErrImagePull) are preserved.
    if prev_status.phase == WorkspacePhase::Failed {
        delete_ephemeral_runtime_objects(&pod_api, &svc_api, &np_api, &sec_api, ws_name).await?;
        let conditions = if prev_status.conditions.is_empty() {
            vec![ready_condition(
                WorkspacePhase::Failed,
                "PodFailed",
                "Workspace Pod failed",
                now,
                ws.status.as_ref(),
            )]
        } else {
            prev_status.conditions.clone()
        };
        let terminal_status = WorkspaceStatus {
            phase: WorkspacePhase::Failed,
            pod_name: None,
            service_name: None,
            secret_name: None,
            node_name: prev_status.node_name.clone(),
            active_connections: 0,
            proxy_connections: BTreeMap::new(),
            last_activity_at: prev_status.last_activity_at,
            idle_shutdown_at: None,
            started_at: prev_status.started_at,
            ready_at: prev_status.ready_at,
            observed_generation: ws.metadata.generation,
            conditions,
            recent_events: prev_status.recent_events.clone(),
        };
        patch_workspace_status_if_changed(
            &ws_api,
            ws_name,
            ws.metadata.resource_version.as_deref(),
            &prev_status,
            terminal_status,
        )
        .await?;
        // Comes back once to remove what a guest left behind
        return Ok(ws
            .spec
            .guest
            .as_ref()
            .map_or_else(Action::await_change, |g| {
                Action::requeue((g.expires_at - now).to_std().unwrap_or_default())
            }));
    }

    let Some(tpl) = tpl_api.get_opt(&ws.spec.template_ref).await? else {
        let msg = format!("WorkspaceTemplate '{}' not found", ws.spec.template_ref);
        let failed_status = WorkspaceStatus {
            phase: WorkspacePhase::Failed,
            pod_name: None,
            service_name: None,
            secret_name: None,
            idle_shutdown_at: None,
            observed_generation: ws.metadata.generation,
            conditions: vec![ready_condition(
                WorkspacePhase::Failed,
                "TemplateNotFound",
                msg,
                now,
                ws.status.as_ref(),
            )],
            ..prev_status.clone()
        };
        patch_workspace_status_if_changed(
            &ws_api,
            ws_name,
            ws.metadata.resource_version.as_deref(),
            &prev_status,
            failed_status,
        )
        .await?;
        return Ok(Action::requeue(Duration::from_secs(30)));
    };

    // DesiredState::Running
    let policy_spec = match tpl.spec.network_policy_ref.as_deref() {
        Some(ref_name) => {
            if let Some(np) = netpol_crd_api.get_opt(ref_name).await? {
                np.spec
            } else {
                warn!(
                    network_policy = %ref_name,
                    workspace = %ws_name,
                    "referenced WorkspaceNetworkPolicy not found; falling back to InternetOnly default"
                );
                WorkspaceNetworkPolicySpec {
                    mode: NetworkPolicyMode::InternetOnly,
                    allow_dns: true,
                    blocked_cidrs: default_blocked_cidrs(),
                    allowed_egress: Vec::new(),
                    allow_internet_in_custom_mode: true,
                }
            }
        }
        None => WorkspaceNetworkPolicySpec {
            mode: NetworkPolicyMode::InternetOnly,
            allow_dns: true,
            blocked_cidrs: default_blocked_cidrs(),
            allowed_egress: Vec::new(),
            allow_internet_in_custom_mode: true,
        },
    };

    // Ensure PVC when persistent
    if !ws.spec.ephemeral && tpl.spec.persistence.mode == PersistenceMode::Persistent {
        let pvc_name = pvc_name_for(&ws);
        match pvc_api.get_opt(&pvc_name).await? {
            Some(existing) if existing.metadata.deletion_timestamp.is_some() => {
                return Ok(Action::requeue(Duration::from_secs(3)));
            }
            Some(existing) if !same_owner(&existing, &ws) => {
                return Err(ReconcileError::VolumeOwner(pvc_name));
            }
            Some(_) => {}
            None => {
                let pvc = build_pvc(&ws, &tpl, sys_ns, ws_ns);
                pvc_api.create(&PostParams::default(), &pvc).await?;
                info!(workspace = ws_name, pvc = %pvc_name, "created workspace PVC");
            }
        }
    }

    // Ensure per-session Secret (preserve existing secret for an active Pod)
    let secret_name = secret_name_for(ws_name);
    if sec_api.get_opt(&secret_name).await?.is_none() {
        let token = generate_session_secret();
        let secret = build_session_secret(
            &ws,
            &tpl,
            &token,
            sys_ns,
            ws_ns,
            &ctx.config.operator.webrtc,
        );
        sec_api.create(&PostParams::default(), &secret).await?;
    }

    // Reconcile NetworkPolicy and Service via Server-Side Apply
    let np = build_network_policy(
        &ws,
        &tpl,
        &policy_spec,
        sys_ns,
        ws_ns,
        &ctx.config.operator.webrtc,
    );
    np_api
        .patch(
            ws_name,
            &PatchParams::apply("keto-operator").force(),
            &Patch::Apply(&np),
        )
        .await?;

    let svc = build_service(&ws, &tpl, sys_ns, ws_ns);
    svc_api
        .patch(
            ws_name,
            &PatchParams::apply("keto-operator").force(),
            &Patch::Apply(&svc),
        )
        .await?;

    let existing_pod = pod_api.get_opt(ws_name).await?;
    let pod = if let Some(p) = existing_pod {
        Some(p)
    } else {
        mirror_pull_secrets(
            &ctx.client,
            sys_ns,
            ws_ns,
            &tpl.spec.container.image_pull_secrets,
        )
        .await;
        let new_pod = build_pod(
            &ws,
            &tpl,
            &secret_name,
            sys_ns,
            ws_ns,
            &ctx.config.operator.webrtc,
            ctx.config.streams.routing_mode,
        );
        let created = pod_api.create(&PostParams::default(), &new_pod).await?;
        info!(workspace = ws_name, "created hardened workspace Pod");
        Some(created)
    };

    let (next_phase, derived_reason, derived_msg) =
        derive_phase_and_reason(&ws, pod.as_ref(), prev_status.phase);
    let started_at = prev_status.started_at.or(Some(now));
    let ready_at = if next_phase == WorkspacePhase::Ready {
        prev_status.ready_at.or(Some(now))
    } else {
        prev_status.ready_at
    };

    if prev_status.phase != WorkspacePhase::Ready
        && next_phase == WorkspacePhase::Ready
        && let Some(start) = started_at
    {
        let cold_start_secs = (now - start).num_milliseconds() as f64 / 1000.0;
        record_cold_start_seconds(&ws.spec.template_ref, cold_start_secs);
    }

    let node_name = pod
        .as_ref()
        .and_then(|p| p.spec.as_ref())
        .and_then(|s| s.node_name.clone());

    let recent_events = fetch_pod_events(&ctx.client, ws_ns, ws_name)
        .await
        .unwrap_or_else(|_| prev_status.recent_events.clone());

    let mut status_for_eval = prev_status.clone();
    status_for_eval.started_at = started_at;
    status_for_eval.ready_at = ready_at;
    let mut ws_for_eval = (*ws).clone();
    ws_for_eval.status = Some(status_for_eval);

    let eval = evaluate_timeouts(
        &ws_for_eval,
        &tpl,
        next_phase,
        now,
        ctx.config.operator.reconcile_interval_secs,
    );

    if eval.should_stop {
        info!(
            workspace = ws_name,
            reason = eval.stop_reason.as_deref().unwrap_or("timeout"),
            "stopping workspace due to lifecycle policy"
        );
        // Reject a timeout computed before a concurrent extension or reconnect.
        let stop_patch = serde_json::json!({
            "metadata": { "resourceVersion": ws.metadata.resource_version },
            "spec": { "desiredState": "Stopped" }
        });
        ws_api
            .patch(ws_name, &PatchParams::default(), &Patch::Merge(&stop_patch))
            .await?;
        return Ok(Action::requeue(Duration::from_secs(1)));
    }

    let (final_phase, cond_reason, cond_msg) = if eval.mark_failed {
        delete_ephemeral_runtime_objects(&pod_api, &svc_api, &np_api, &sec_api, ws_name).await?;
        let detail = recent_events
            .last()
            .filter(|e| e.event_type.as_deref() == Some("Warning") && !e.message.is_empty())
            .map_or_default(|e| format!(" ({}: {})", e.reason, e.message));
        (
            WorkspacePhase::Failed,
            "StartupTimeout".to_string(),
            format!(
                "{}{detail}",
                eval.failure_reason
                    .unwrap_or_else(|| "Workspace startup timed out".to_string())
            ),
        )
    } else if next_phase == WorkspacePhase::Failed {
        delete_ephemeral_runtime_objects(&pod_api, &svc_api, &np_api, &sec_api, ws_name).await?;
        (WorkspacePhase::Failed, derived_reason, derived_msg)
    } else if next_phase == WorkspacePhase::Ready {
        (
            WorkspacePhase::Ready,
            "SelkiesHealthy".to_string(),
            format!(
                "Selkies endpoint reachable on port {}",
                tpl.spec.selkies.port
            ),
        )
    } else {
        (next_phase, derived_reason, derived_msg)
    };

    let active_connections = if prev_status.proxy_connections.is_empty() {
        prev_status.active_connections
    } else {
        prev_status.proxy_connections.values().copied().sum()
    };

    let next_status = WorkspaceStatus {
        phase: final_phase,
        pod_name: if final_phase == WorkspacePhase::Failed {
            None
        } else {
            Some(ws_name.to_string())
        },
        service_name: if final_phase == WorkspacePhase::Failed {
            None
        } else {
            Some(ws_name.to_string())
        },
        secret_name: if final_phase == WorkspacePhase::Failed {
            None
        } else {
            Some(secret_name)
        },
        node_name,
        active_connections,
        proxy_connections: prev_status.proxy_connections.clone(),
        last_activity_at: prev_status.last_activity_at,
        idle_shutdown_at: if final_phase == WorkspacePhase::Failed {
            None
        } else {
            eval.next_idle_shutdown_at
        },
        started_at,
        ready_at,
        observed_generation: ws.metadata.generation,
        conditions: vec![ready_condition(
            final_phase,
            cond_reason,
            cond_msg,
            now,
            ws.status.as_ref(),
        )],
        recent_events,
    };

    patch_workspace_status_if_changed(
        &ws_api,
        ws_name,
        ws.metadata.resource_version.as_deref(),
        &prev_status,
        next_status,
    )
    .await?;
    if final_phase == WorkspacePhase::Failed {
        Ok(Action::await_change())
    } else {
        Ok(Action::requeue(eval.requeue_after))
    }
}

async fn cleanup_workspace(ws: Arc<Workspace>, ctx: &Context) -> Result<Action, ReconcileError> {
    let ws_name = ws
        .metadata
        .name
        .as_deref()
        .ok_or(ReconcileError::MissingName)?;
    let ws_ns = &ctx.config.kubernetes.workspaces_namespace;

    let pod_api: Api<Pod> = Api::namespaced(ctx.client.clone(), ws_ns);
    let svc_api: Api<Service> = Api::namespaced(ctx.client.clone(), ws_ns);
    let sec_api: Api<Secret> = Api::namespaced(ctx.client.clone(), ws_ns);
    let np_api: Api<NetworkPolicy> = Api::namespaced(ctx.client.clone(), ws_ns);
    let pvc_api: Api<PersistentVolumeClaim> = Api::namespaced(ctx.client.clone(), ws_ns);

    delete_ephemeral_runtime_objects(&pod_api, &svc_api, &np_api, &sec_api, ws_name).await?;

    // Only persistent workspaces own a PVC; never delete another workspace's PVC from an ephemeral instance.
    if !ws.spec.ephemeral {
        let pvc_name = pvc_name_for(&ws);
        let referenced_by_other = ctx.ws_store.as_ref().is_some_and(|store| {
            store.state().iter().any(|other| {
                other.metadata.name.as_deref() != Some(ws_name)
                    && !other.spec.ephemeral
                    && pvc_name_for(other) == pvc_name
            })
        });
        if !referenced_by_other {
            delete_if_exists(&pvc_api, &pvc_name).await?;
        }
    }

    update_active_gauge(ctx.ws_store.as_ref(), Some(ws_name));

    info!(
        workspace = ws_name,
        ephemeral = ws.spec.ephemeral,
        "cleaned up workspace resources"
    );
    Ok(Action::await_change())
}

async fn delete_ephemeral_runtime_objects(
    pod_api: &Api<Pod>,
    svc_api: &Api<Service>,
    np_api: &Api<NetworkPolicy>,
    sec_api: &Api<Secret>,
    ws_name: &str,
) -> Result<(), ReconcileError> {
    delete_if_exists(pod_api, ws_name).await?;
    delete_if_exists(svc_api, ws_name).await?;
    delete_if_exists(np_api, ws_name).await?;
    let secret_name = secret_name_for(ws_name);
    delete_if_exists(sec_api, &secret_name).await?;
    Ok(())
}

async fn delete_if_exists<K>(api: &Api<K>, name: &str) -> Result<(), kube::Error>
where
    K: kube::Resource<DynamicType = ()> + Clone + serde::de::DeserializeOwned + std::fmt::Debug,
{
    match api.delete(name, &DeleteParams::default()).await {
        Ok(_) => Ok(()),
        Err(kube::Error::Api(ae)) if ae.code == 404 => Ok(()),
        Err(err) => Err(err),
    }
}

async fn patch_workspace_status_if_changed(
    api: &Api<Workspace>,
    name: &str,
    version: Option<&str>,
    prev: &WorkspaceStatus,
    next: WorkspaceStatus,
) -> Result<(), kube::Error> {
    if prev == &next {
        return Ok(());
    }
    // Merge patches retain omitted fields. Explicitly remove fields cleared by this transition.
    let mut payload =
        serde_json::json!({ "metadata": { "resourceVersion": version }, "status": next });
    if let Some(fields) = serde_json::json!(prev).as_object() {
        for key in fields.keys() {
            if payload["status"].get(key).is_none() {
                payload["status"][key] = serde_json::Value::Null;
            }
        }
    }
    api.patch_status(name, &PatchParams::default(), &Patch::Merge(&payload))
        .await?;
    Ok(())
}

async fn fetch_pod_events(
    client: &Client,
    workspaces_namespace: &str,
    pod_name: &str,
) -> Result<Vec<WorkspaceEvent>, kube::Error> {
    let event_api: Api<K8sEvent> = Api::namespaced(client.clone(), workspaces_namespace);
    let lp = ListParams::default().fields(&format!(
        "involvedObject.kind=Pod,involvedObject.name={pod_name}"
    ));
    let list = event_api.list(&lp).await?;
    let mut events: Vec<WorkspaceEvent> = list
        .items
        .into_iter()
        .map(|ev| {
            let ts: DateTime<Utc> = ev
                .last_timestamp
                .map(|t| jiff_to_chrono(t.0))
                .or_else(|| ev.event_time.map(|t| jiff_to_chrono(t.0)))
                .or_else(|| ev.metadata.creation_timestamp.map(|t| jiff_to_chrono(t.0)))
                .unwrap_or_else(Utc::now);
            WorkspaceEvent {
                timestamp: ts,
                reason: ev.reason.unwrap_or_else(|| "Event".to_string()),
                message: ev.message.unwrap_or_default(),
                event_type: ev.type_,
            }
        })
        .collect();

    events.sort_by_key(|e| e.timestamp);
    if events.len() > 15 {
        events.drain(0..(events.len() - 15));
    }
    Ok(events)
}

async fn reconcile_prepull(
    _tpl: Arc<WorkspaceTemplate>,
    ctx: Arc<Context>,
) -> Result<Action, ReconcileError> {
    record_reconcile("WorkspaceTemplate");
    let tpl_api: Api<WorkspaceTemplate> =
        Api::namespaced(ctx.client.clone(), &ctx.config.kubernetes.system_namespace);
    let ds_api: Api<DaemonSet> = Api::namespaced(
        ctx.client.clone(),
        &ctx.config.kubernetes.workspaces_namespace,
    );

    let templates = tpl_api.list(&ListParams::default()).await?;
    let pull_secrets: BTreeSet<String> = templates
        .items
        .iter()
        .flat_map(|t| t.spec.container.image_pull_secrets.iter().cloned())
        .collect();
    mirror_pull_secrets(
        &ctx.client,
        &ctx.config.kubernetes.system_namespace,
        &ctx.config.kubernetes.workspaces_namespace,
        &pull_secrets.into_iter().collect::<Vec<_>>(),
    )
    .await;
    let desired = build_prepull_daemonsets(
        &templates.items,
        &ctx.config.kubernetes.workspaces_namespace,
        &ctx.config.operator.prepull_pause_image,
    );

    let mut desired_names = BTreeSet::new();
    for ds in desired {
        let Some(name) = ds.metadata.name.clone() else {
            continue;
        };
        desired_names.insert(name.clone());
        ds_api
            .patch(
                &name,
                &PatchParams::apply("keto-operator").force(),
                &Patch::Apply(&ds),
            )
            .await?;
    }

    let existing = ds_api
        .list(&ListParams::default().labels(&format!("{LABEL_K8S_COMPONENT}={COMPONENT_PREPULL}")))
        .await?;
    for ds in existing.items {
        if let Some(name) = ds.metadata.name.as_deref()
            && !desired_names.contains(name)
        {
            delete_if_exists(&ds_api, name).await?;
        }
    }
    if !desired_names.contains(PREPULL_DAEMONSET_NAME) {
        delete_if_exists(&ds_api, PREPULL_DAEMONSET_NAME).await?;
    }

    Ok(Action::requeue(Duration::from_secs(300)))
}

fn error_policy_workspace(
    _ws: Arc<Workspace>,
    err: &kube::runtime::finalizer::Error<ReconcileError>,
    _ctx: Arc<Context>,
) -> Action {
    record_reconcile_error("Workspace");
    warn!(error = %err, "workspace reconciliation failed; backing off");
    Action::requeue(Duration::from_secs(10))
}

fn error_policy_prepull(
    _tpl: Arc<WorkspaceTemplate>,
    err: &ReconcileError,
    _ctx: Arc<Context>,
) -> Action {
    record_reconcile_error("WorkspaceTemplate");
    warn!(error = %err, "prepull reconciliation failed; backing off");
    Action::requeue(Duration::from_secs(30))
}

/// Pure helper kept for potential external unit verification of label maps.
#[allow(dead_code)]
fn _assert_labels(map: &BTreeMap<String, String>) -> bool {
    map.contains_key(LABEL_WORKSPACE)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_volume_is_only_mounted_for_its_owner() {
        let spec = serde_json::json!({
            "templateRef": "zed",
            "owner": { "uid": "uid-anna", "username": "anna" },
        });
        let ws = Workspace {
            metadata: ObjectMeta::default(),
            spec: serde_json::from_value(spec).unwrap(),
            status: None,
        };
        let volume = |uid: &str| PersistentVolumeClaim {
            metadata: ObjectMeta {
                labels: Some(BTreeMap::from([(LABEL_OWNER_UID.into(), uid.into())])),
                ..Default::default()
            },
            ..Default::default()
        };
        assert!(same_owner(&volume("uid-anna"), &ws));
        assert!(!same_owner(&volume("uid-other"), &ws));
        assert!(same_owner(&PersistentVolumeClaim::default(), &ws));
    }
}
