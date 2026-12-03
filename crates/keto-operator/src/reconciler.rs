use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use chrono::{DateTime, Utc};
use futures::StreamExt;
use k8s_openapi::api::apps::v1::DaemonSet;
use k8s_openapi::api::core::v1::{Event as K8sEvent, PersistentVolumeClaim, Pod, Secret, Service};
use k8s_openapi::api::networking::v1::NetworkPolicy;
use keto_crds::{
    ANNOTATION_RESET_PVC, DesiredState, FINALIZER_WORKSPACE, LABEL_WORKSPACE,
    LABEL_WORKSPACE_NAMESPACE, NetworkPolicyMode, PREPULL_DAEMONSET_NAME, PersistenceMode,
    Workspace, WorkspaceEvent, WorkspaceNetworkPolicy, WorkspaceNetworkPolicySpec, WorkspacePhase,
    WorkspaceStatus, WorkspaceTemplate, default_blocked_cidrs,
};
use kube::api::{Api, DeleteParams, ListParams, Patch, PatchParams};
use kube::runtime::controller::{Action, Controller};
use kube::runtime::finalizer::{Event as FinalizerEvent, finalizer};
use kube::runtime::reflector::{ObjectRef, Store};
use kube::runtime::watcher;
use kube::{Client, ResourceExt};
use thiserror::Error;
use tokio::sync::watch;
use tracing::{error, info, warn};

use crate::config::OperatorConfig;
use crate::leader::{renew_leader_loop, resolve_holder_identity, wait_until_leader};
use crate::lifecycle::{derive_phase, evaluate_timeouts, jiff_to_chrono, ready_condition};
use crate::metrics::{
    record_cold_start_seconds, record_reconcile, record_reconcile_error,
    set_active_workspaces_count,
};
use crate::resources::{
    build_network_policy, build_pod, build_prepull_daemonset, build_pvc, build_service,
    build_session_secret, generate_session_secret, pvc_name_for, secret_name_for,
};

#[derive(Debug, Error)]
pub enum ReconcileError {
    #[error("kubernetes API error: {0}")]
    Kube(#[from] kube::Error),
    #[error("workspace object has no name")]
    MissingName,
}

#[derive(Clone)]
struct Context {
    client: Client,
    config: OperatorConfig,
    ws_store: Option<Store<Workspace>>,
}

/// Runs the workspace and template-prepuller Kubernetes controllers with optional
/// Lease-based leader election and graceful shutdown.
pub async fn run_operator(
    client: Client,
    config: OperatorConfig,
    metrics_handle: Option<metrics_exporter_prometheus::PrometheusHandle>,
    mut shutdown: watch::Receiver<bool>,
) -> anyhow::Result<()> {
    let metrics_task = metrics_handle.map(|handle| {
        let bind = config.metrics_bind.clone();
        let rx = shutdown.clone();
        tokio::spawn(async move {
            if let Err(err) = crate::metrics::serve_metrics(&bind, handle, rx).await {
                error!(error = %err, "operator metrics server exited");
            }
        })
    });

    let leader_identity = resolve_holder_identity(&config.leader_election);
    if config.leader_election.enabled {
        let acquired = wait_until_leader(
            &client,
            &config.system_namespace,
            &config.leader_election,
            &leader_identity,
            &mut shutdown,
        )
        .await;
        if !acquired {
            if let Some(handle) = metrics_task {
                let _ = handle.await;
            }
            return Ok(());
        }
    }

    let ws_api: Api<Workspace> = Api::namespaced(client.clone(), &config.system_namespace);
    let pod_api: Api<Pod> = Api::namespaced(client.clone(), &config.workspaces_namespace);
    let tpl_api: Api<WorkspaceTemplate> = Api::namespaced(client.clone(), &config.system_namespace);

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
        config: config.clone(),
        ws_store: Some(ws_store),
    });

    let mut ws_shutdown_rx = shutdown.clone();
    let ws_future = ws_controller
        .graceful_shutdown_on(async move {
            while !*ws_shutdown_rx.borrow() {
                if ws_shutdown_rx.changed().await.is_err() {
                    break;
                }
            }
        })
        .run(reconcile_workspace, error_policy_workspace, ctx.clone())
        .for_each(|res| async move {
            if let Err(err) = res {
                error!(error = %err, "workspace controller stream error");
            }
        });

    let prepull_ctx = Arc::new(Context {
        client: client.clone(),
        config: config.clone(),
        ws_store: None,
    });

    let mut prepull_shutdown_rx = shutdown.clone();
    let prepull_enabled = config.prepull_enabled;
    let prepull_future = async move {
        if prepull_enabled {
            Controller::new(tpl_api, watcher::Config::default())
                .graceful_shutdown_on(async move {
                    while !*prepull_shutdown_rx.borrow() {
                        if prepull_shutdown_rx.changed().await.is_err() {
                            break;
                        }
                    }
                })
                .run(reconcile_prepull, error_policy_prepull, prepull_ctx)
                .for_each(|res| async move {
                    if let Err(err) = res {
                        error!(error = %err, "prepull controller stream error");
                    }
                })
                .await;
        } else {
            while !*prepull_shutdown_rx.borrow() {
                if prepull_shutdown_rx.changed().await.is_err() {
                    break;
                }
            }
        }
    };

    if config.leader_election.enabled {
        let renew_future = renew_leader_loop(
            client,
            config.system_namespace.clone(),
            config.leader_election.clone(),
            leader_identity,
            shutdown,
        );
        tokio::select! {
            _ = ws_future => {}
            _ = prepull_future => {}
            _ = renew_future => {
                warn!("leader election loop ended; stopping controllers");
            }
        }
    } else {
        tokio::join!(ws_future, prepull_future);
    }

    if let Some(handle) = metrics_task {
        let _ = handle.await;
    }

    Ok(())
}

async fn reconcile_workspace(
    ws: Arc<Workspace>,
    ctx: Arc<Context>,
) -> Result<Action, kube::runtime::finalizer::Error<ReconcileError>> {
    record_reconcile("Workspace");
    let ws_api: Api<Workspace> = Api::namespaced(ctx.client.clone(), &ctx.config.system_namespace);

    finalizer(&ws_api, FINALIZER_WORKSPACE, ws, |event| async move {
        match event {
            FinalizerEvent::Apply(ws) => apply_workspace(ws, &ctx).await,
            FinalizerEvent::Cleanup(ws) => cleanup_workspace(ws, &ctx).await,
        }
    })
    .await
}

async fn apply_workspace(ws: Arc<Workspace>, ctx: &Context) -> Result<Action, ReconcileError> {
    let ws_name = ws
        .metadata
        .name
        .as_deref()
        .ok_or(ReconcileError::MissingName)?;
    let sys_ns = &ctx.config.system_namespace;
    let ws_ns = &ctx.config.workspaces_namespace;
    let now = Utc::now();

    if let Some(store) = &ctx.ws_store {
        let active_count = store
            .state()
            .iter()
            .filter(|w| {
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

    let ws_api: Api<Workspace> = Api::namespaced(ctx.client.clone(), sys_ns);
    let tpl_api: Api<WorkspaceTemplate> = Api::namespaced(ctx.client.clone(), sys_ns);
    let netpol_crd_api: Api<WorkspaceNetworkPolicy> = Api::namespaced(ctx.client.clone(), sys_ns);

    let pod_api: Api<Pod> = Api::namespaced(ctx.client.clone(), ws_ns);
    let svc_api: Api<Service> = Api::namespaced(ctx.client.clone(), ws_ns);
    let sec_api: Api<Secret> = Api::namespaced(ctx.client.clone(), ws_ns);
    let pvc_api: Api<PersistentVolumeClaim> = Api::namespaced(ctx.client.clone(), ws_ns);
    let np_api: Api<NetworkPolicy> = Api::namespaced(ctx.client.clone(), ws_ns);

    let Some(tpl) = tpl_api.get_opt(&ws.spec.template_ref).await? else {
        let msg = format!("WorkspaceTemplate '{}' not found", ws.spec.template_ref);
        patch_workspace_status(
            &ws_api,
            ws_name,
            WorkspaceStatus {
                phase: WorkspacePhase::Failed,
                observed_generation: ws.metadata.generation,
                conditions: vec![ready_condition(
                    WorkspacePhase::Failed,
                    "TemplateNotFound",
                    msg,
                    now,
                    ws.status.as_ref(),
                )],
                ..ws.status.clone().unwrap_or_default()
            },
        )
        .await?;
        return Ok(Action::requeue(Duration::from_secs(30)));
    };

    // Handle PVC reset annotation safely: stop Pod first, wipe PVC, then clear annotation.
    let reset_requested = ws
        .metadata
        .annotations
        .as_ref()
        .and_then(|a| a.get(ANNOTATION_RESET_PVC))
        .is_some_and(|v| v == "true");

    if reset_requested
        && !ws.spec.ephemeral
        && tpl.spec.persistence.mode == PersistenceMode::Persistent
    {
        if pod_api.get_opt(ws_name).await?.is_some() {
            delete_if_exists(&pod_api, ws_name).await?;
            return Ok(Action::requeue(Duration::from_secs(2)));
        }
        let pvc_name = pvc_name_for(&ws);
        if pvc_api.get_opt(&pvc_name).await?.is_some() {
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
        ws_api
            .patch(ws_name, &PatchParams::default(), &Patch::Merge(&patch))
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
        let prev = ws.status.clone().unwrap_or_default();
        let next_status = WorkspaceStatus {
            phase,
            pod_name: if pod_still_exists {
                prev.pod_name.clone()
            } else {
                None
            },
            service_name: None,
            secret_name: None,
            node_name: None,
            active_connections: 0,
            last_activity_at: prev.last_activity_at,
            idle_shutdown_at: None,
            started_at: None,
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
            recent_events: prev.recent_events,
        };
        patch_workspace_status(&ws_api, ws_name, next_status).await?;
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

    // DesiredState::Running
    let policy_spec = match tpl.spec.network_policy_ref.as_deref() {
        Some(ref_name) => match netpol_crd_api.get_opt(ref_name).await? {
            Some(np) => np.spec,
            None => {
                let msg = format!("WorkspaceNetworkPolicy '{ref_name}' not found");
                patch_workspace_status(
                    &ws_api,
                    ws_name,
                    WorkspaceStatus {
                        phase: WorkspacePhase::Failed,
                        observed_generation: ws.metadata.generation,
                        conditions: vec![ready_condition(
                            WorkspacePhase::Failed,
                            "NetworkPolicyNotFound",
                            msg,
                            now,
                            ws.status.as_ref(),
                        )],
                        ..ws.status.clone().unwrap_or_default()
                    },
                )
                .await?;
                return Ok(Action::requeue(Duration::from_secs(15)));
            }
        },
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
            Some(_) => {}
            None => {
                let pvc = build_pvc(&ws, &tpl, sys_ns, ws_ns);
                pvc_api.create(&Default::default(), &pvc).await?;
                info!(workspace = ws_name, pvc = %pvc_name, "created workspace PVC");
            }
        }
    }

    // Ensure per-session Secret (preserve existing secret for an active Pod)
    let secret_name = secret_name_for(ws_name);
    if sec_api.get_opt(&secret_name).await?.is_none() {
        let token = generate_session_secret();
        let secret = build_session_secret(&ws, &tpl, &token, sys_ns, ws_ns, &ctx.config.webrtc);
        sec_api.create(&Default::default(), &secret).await?;
    }

    // Reconcile NetworkPolicy and Service via Server-Side Apply
    let np = build_network_policy(&ws, &tpl, &policy_spec, sys_ns, ws_ns);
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

    let prev_status = ws.status.clone().unwrap_or_default();
    let existing_pod = pod_api.get_opt(ws_name).await?;
    let pod = match existing_pod {
        Some(p) => Some(p),
        None if prev_status.phase != WorkspacePhase::Failed => {
            let new_pod = build_pod(&ws, &tpl, &secret_name, sys_ns, ws_ns, &ctx.config.webrtc);
            let created = pod_api.create(&Default::default(), &new_pod).await?;
            info!(workspace = ws_name, "created hardened workspace Pod");
            Some(created)
        }
        None => None,
    };

    let next_phase = derive_phase(&ws, pod.as_ref(), prev_status.phase);
    let started_at = prev_status.started_at.or(Some(now));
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
    let mut ws_for_eval = (*ws).clone();
    ws_for_eval.status = Some(status_for_eval);

    let eval = evaluate_timeouts(
        &ws_for_eval,
        &tpl,
        next_phase,
        now,
        ctx.config.reconcile_interval_secs,
    );

    if eval.should_stop {
        info!(
            workspace = ws_name,
            reason = eval.stop_reason.as_deref().unwrap_or("timeout"),
            "stopping workspace due to lifecycle policy"
        );
        let stop_patch = serde_json::json!({
            "spec": { "desiredState": "Stopped" }
        });
        ws_api
            .patch(ws_name, &PatchParams::default(), &Patch::Merge(&stop_patch))
            .await?;
    }

    let (final_phase, cond_reason, cond_msg) = if eval.mark_failed {
        delete_ephemeral_runtime_objects(&pod_api, &svc_api, &np_api, &sec_api, ws_name).await?;
        (
            WorkspacePhase::Failed,
            "StartupTimeout",
            eval.failure_reason
                .unwrap_or_else(|| "Workspace startup timed out".to_string()),
        )
    } else {
        match next_phase {
            WorkspacePhase::Ready => (
                WorkspacePhase::Ready,
                "SelkiesHealthy",
                format!(
                    "Selkies endpoint reachable on port {}",
                    tpl.spec.selkies.port
                ),
            ),
            WorkspacePhase::PullingImage => (
                WorkspacePhase::PullingImage,
                "PullingImage",
                "Pulling workspace container image".to_string(),
            ),
            WorkspacePhase::Starting => (
                WorkspacePhase::Starting,
                "StartingContainer",
                "Container running; waiting for Selkies readiness".to_string(),
            ),
            WorkspacePhase::Failed => (
                WorkspacePhase::Failed,
                "PodFailed",
                "Workspace Pod failed".to_string(),
            ),
            other => (
                other,
                "Pending",
                "Waiting for Kubernetes Pod scheduling".to_string(),
            ),
        }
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
        active_connections: prev_status.active_connections,
        last_activity_at: prev_status.last_activity_at,
        idle_shutdown_at: eval.next_idle_shutdown_at,
        started_at,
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

    patch_workspace_status(&ws_api, ws_name, next_status).await?;
    Ok(Action::requeue(eval.requeue_after))
}

async fn cleanup_workspace(ws: Arc<Workspace>, ctx: &Context) -> Result<Action, ReconcileError> {
    let ws_name = ws
        .metadata
        .name
        .as_deref()
        .ok_or(ReconcileError::MissingName)?;
    let ws_ns = &ctx.config.workspaces_namespace;

    let pod_api: Api<Pod> = Api::namespaced(ctx.client.clone(), ws_ns);
    let svc_api: Api<Service> = Api::namespaced(ctx.client.clone(), ws_ns);
    let sec_api: Api<Secret> = Api::namespaced(ctx.client.clone(), ws_ns);
    let np_api: Api<NetworkPolicy> = Api::namespaced(ctx.client.clone(), ws_ns);
    let pvc_api: Api<PersistentVolumeClaim> = Api::namespaced(ctx.client.clone(), ws_ns);

    delete_ephemeral_runtime_objects(&pod_api, &svc_api, &np_api, &sec_api, ws_name).await?;

    if ws.spec.ephemeral {
        let pvc_name = pvc_name_for(&ws);
        delete_if_exists(&pvc_api, &pvc_name).await?;
    }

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

async fn patch_workspace_status(
    api: &Api<Workspace>,
    name: &str,
    status: WorkspaceStatus,
) -> Result<(), kube::Error> {
    let payload = serde_json::json!({ "status": status });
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
        Api::namespaced(ctx.client.clone(), &ctx.config.system_namespace);
    let ds_api: Api<DaemonSet> =
        Api::namespaced(ctx.client.clone(), &ctx.config.workspaces_namespace);

    let templates = tpl_api.list(&ListParams::default()).await?;
    match build_prepull_daemonset(
        &templates.items,
        &ctx.config.workspaces_namespace,
        &ctx.config.prepull_pause_image,
    ) {
        Some(ds) => {
            ds_api
                .patch(
                    PREPULL_DAEMONSET_NAME,
                    &PatchParams::apply("keto-operator").force(),
                    &Patch::Apply(&ds),
                )
                .await?;
        }
        None => {
            delete_if_exists(&ds_api, PREPULL_DAEMONSET_NAME).await?;
        }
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
