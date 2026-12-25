use chrono::{DateTime, Duration, Utc};
use k8s_openapi::api::core::v1::Pod;
use keto_core::{
    DesiredState, Workspace, WorkspaceCondition, WorkspacePhase, WorkspaceStatus,
    WorkspaceTemplate, parse_duration,
};

const DEFAULT_IDLE_TIMEOUT_SECS: i64 = 1800;
const DEFAULT_MAX_DURATION_SECS: i64 = 43200;
const DEFAULT_STARTUP_TIMEOUT_SECS: i64 = 180;

/// Outcome of evaluating a workspace's lifecycle timeouts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TimeoutEvaluation {
    pub should_stop: bool,
    pub stop_reason: Option<String>,
    pub mark_failed: bool,
    pub failure_reason: Option<String>,
    pub next_idle_shutdown_at: Option<DateTime<Utc>>,
    pub requeue_after: std::time::Duration,
}

/// Derives `(WorkspacePhase, condition_reason, condition_message)` from desired state,
/// existing Pod status/conditions, and current workspace phase.
#[must_use]
pub fn derive_phase_and_reason(
    ws: &Workspace,
    pod: Option<&Pod>,
    current_phase: WorkspacePhase,
) -> (WorkspacePhase, String, String) {
    if ws.metadata.deletion_timestamp.is_some() {
        return (
            WorkspacePhase::Stopping,
            "Terminating".to_string(),
            "Workspace is terminating".to_string(),
        );
    }

    match ws.spec.desired_state {
        DesiredState::Stopped => {
            if pod.is_some() {
                (
                    WorkspacePhase::Stopping,
                    "WorkspaceStopped".to_string(),
                    "Stopping workspace Pod".to_string(),
                )
            } else {
                (
                    WorkspacePhase::Stopped,
                    "WorkspaceStopped".to_string(),
                    "Workspace is stopped".to_string(),
                )
            }
        }
        DesiredState::Running => {
            let Some(pod) = pod else {
                if current_phase == WorkspacePhase::Failed {
                    return (
                        WorkspacePhase::Failed,
                        "PodFailed".to_string(),
                        "Workspace Pod failed".to_string(),
                    );
                }
                return (
                    WorkspacePhase::Pending,
                    "Pending".to_string(),
                    "Waiting for workspace Pod creation".to_string(),
                );
            };

            // The pod of the last run is still shutting down after a quick stop and start, or a retry.
            // It may still look ready, or carry the failure that was just retried.
            if pod.metadata.deletion_timestamp.is_some() {
                return (
                    WorkspacePhase::Pending,
                    "PreviousPodStopping".to_string(),
                    "Waiting for the previous session to shut down".to_string(),
                );
            }

            let status = pod.status.as_ref();
            let pod_phase = status.and_then(|s| s.phase.as_deref()).unwrap_or("Pending");

            if let Some(init_statuses) = status.and_then(|s| s.init_container_statuses.as_ref()) {
                for cs in init_statuses {
                    if let Some(waiting) = cs.state.as_ref().and_then(|s| s.waiting.as_ref()) {
                        let reason = waiting.reason.as_deref().unwrap_or("");
                        let detail = waiting
                            .message
                            .as_deref()
                            .filter(|m| !m.is_empty())
                            .unwrap_or("Initializing workspace container");
                        if matches!(
                            reason,
                            "CrashLoopBackOff"
                                | "CreateContainerConfigError"
                                | "CreateContainerError"
                                | "RunContainerError"
                                | "InvalidImageName"
                        ) {
                            return (
                                WorkspacePhase::Failed,
                                reason.to_string(),
                                format!("Init container '{}': {detail}", cs.name),
                            );
                        }
                        if matches!(
                            reason,
                            "PodInitializing" | "Pulling" | "ErrImagePull" | "ImagePullBackOff"
                        ) {
                            return (
                                WorkspacePhase::PullingImage,
                                reason.to_string(),
                                detail.to_string(),
                            );
                        }
                    }
                    if let Some(term) = cs.state.as_ref().and_then(|s| s.terminated.as_ref())
                        && (term.exit_code != 0 || term.reason.as_deref() == Some("OOMKilled"))
                    {
                        let reason = term.reason.as_deref().unwrap_or("InitFailed");
                        let msg = term.message.as_deref().unwrap_or("init container failed");
                        return (
                            WorkspacePhase::Failed,
                            reason.to_string(),
                            format!(
                                "Init container '{}' exited ({}): {msg}",
                                cs.name, term.exit_code
                            ),
                        );
                    }
                }
            }

            if let Some(statuses) = status.and_then(|s| s.container_statuses.as_ref()) {
                for cs in statuses {
                    if cs.ready {
                        return (
                            WorkspacePhase::Ready,
                            "SelkiesHealthy".to_string(),
                            "Workspace container is ready".to_string(),
                        );
                    }
                    if let Some(waiting) = cs.state.as_ref().and_then(|s| s.waiting.as_ref()) {
                        let reason = waiting.reason.as_deref().unwrap_or("");
                        let detail = waiting.message.as_deref().filter(|m| !m.is_empty());
                        if matches!(
                            reason,
                            "CrashLoopBackOff"
                                | "CreateContainerConfigError"
                                | "CreateContainerError"
                                | "RunContainerError"
                                | "InvalidImageName"
                        ) {
                            return (
                                WorkspacePhase::Failed,
                                reason.to_string(),
                                detail
                                    .unwrap_or("Workspace container failed to start")
                                    .to_string(),
                            );
                        }
                        if matches!(reason, "ErrImagePull" | "ImagePullBackOff") {
                            return (
                                WorkspacePhase::PullingImage,
                                reason.to_string(),
                                detail
                                    .unwrap_or("Failed to pull workspace container image")
                                    .to_string(),
                            );
                        }
                        if matches!(reason, "ContainerCreating" | "Pulling") {
                            return (
                                WorkspacePhase::PullingImage,
                                reason.to_string(),
                                detail
                                    .unwrap_or("Pulling workspace container image")
                                    .to_string(),
                            );
                        }
                    }
                    if let Some(term) = cs.state.as_ref().and_then(|s| s.terminated.as_ref()) {
                        let reason = term.reason.as_deref().unwrap_or("ContainerTerminated");
                        if term.exit_code != 0 || reason == "OOMKilled" {
                            let detail = term
                                .message
                                .as_deref()
                                .filter(|m| !m.is_empty())
                                .unwrap_or(reason);
                            return (
                                WorkspacePhase::Failed,
                                reason.to_string(),
                                format!("Container exited ({}): {detail}", term.exit_code),
                            );
                        }
                        return (
                            WorkspacePhase::Stopped,
                            reason.to_string(),
                            "Workspace container exited cleanly".to_string(),
                        );
                    }
                    if cs.state.as_ref().and_then(|s| s.running.as_ref()).is_some() {
                        return (
                            WorkspacePhase::Starting,
                            "StartingContainer".to_string(),
                            "Container running; waiting for Selkies readiness".to_string(),
                        );
                    }
                }
            }

            if let Some(cond) = status
                .and_then(|s| s.conditions.as_ref())
                .and_then(|conds| {
                    conds
                        .iter()
                        .find(|c| c.type_ == "PodScheduled" && c.status == "False")
                })
            {
                let reason = cond.reason.as_deref().unwrap_or("Unschedulable");
                let msg = cond
                    .message
                    .as_deref()
                    .unwrap_or("Waiting for Kubernetes node scheduling");
                return (WorkspacePhase::Pending, reason.to_string(), msg.to_string());
            }

            if pod_phase == "Failed" {
                let reason = status
                    .and_then(|s| s.reason.as_deref())
                    .unwrap_or("PodFailed");
                let msg = status
                    .and_then(|s| s.message.as_deref())
                    .unwrap_or("Workspace Pod failed");
                return (WorkspacePhase::Failed, reason.to_string(), msg.to_string());
            }

            if pod_phase == "Running" {
                (
                    WorkspacePhase::Starting,
                    "StartingContainer".to_string(),
                    "Container running; waiting for Selkies readiness".to_string(),
                )
            } else {
                (
                    WorkspacePhase::Pending,
                    "Pending".to_string(),
                    "Waiting for Kubernetes Pod scheduling".to_string(),
                )
            }
        }
    }
}

/// Derives the next [`WorkspacePhase`] from desired state, existing Pod state, and current status.
#[must_use]
pub fn derive_phase(
    ws: &Workspace,
    pod: Option<&Pod>,
    current_phase: WorkspacePhase,
) -> WorkspacePhase {
    derive_phase_and_reason(ws, pod, current_phase).0
}

/// Converts a `k8s-openapi` jiff timestamp into a `chrono::DateTime<Utc>`.
#[must_use]
pub fn jiff_to_chrono(ts: k8s_openapi::jiff::Timestamp) -> DateTime<Utc> {
    DateTime::from_timestamp(
        ts.as_second(),
        u32::try_from(ts.subsec_nanosecond()).unwrap_or(0),
    )
    .unwrap_or_else(Utc::now)
}

/// Evaluates idle timeout, max duration, and startup timeout for a running workspace.
#[must_use]
pub fn evaluate_timeouts(
    ws: &Workspace,
    tpl: &WorkspaceTemplate,
    phase: WorkspacePhase,
    now: DateTime<Utc>,
    default_requeue_secs: u64,
) -> TimeoutEvaluation {
    let default_requeue = std::time::Duration::from_secs(default_requeue_secs.max(5));

    if ws.spec.desired_state == DesiredState::Stopped
        || ws.metadata.deletion_timestamp.is_some()
        || phase == WorkspacePhase::Failed
    {
        return TimeoutEvaluation {
            should_stop: false,
            stop_reason: None,
            mark_failed: false,
            failure_reason: None,
            next_idle_shutdown_at: None,
            requeue_after: default_requeue,
        };
    }

    let status = ws.status.as_ref();
    let idle_timeout = parse_duration(&tpl.spec.lifecycle.idle_timeout)
        .unwrap_or_else(|_| Duration::seconds(DEFAULT_IDLE_TIMEOUT_SECS));
    let max_duration = parse_duration(&tpl.spec.lifecycle.max_duration)
        .unwrap_or_else(|_| Duration::seconds(DEFAULT_MAX_DURATION_SECS));
    let startup_timeout = parse_duration(&tpl.spec.lifecycle.startup_timeout)
        .unwrap_or_else(|_| Duration::seconds(DEFAULT_STARTUP_TIMEOUT_SECS));

    // Only enforce startupTimeout before the workspace has reached Ready for the first time.
    let never_ready = status.and_then(|s| s.ready_at).is_none();
    if never_ready
        && matches!(
            phase,
            WorkspacePhase::Pending | WorkspacePhase::PullingImage | WorkspacePhase::Starting
        )
    {
        let boot_since = status.and_then(|s| s.started_at).or_else(|| {
            ws.metadata
                .creation_timestamp
                .as_ref()
                .map(|t| jiff_to_chrono(t.0))
        });
        if let Some(since) = boot_since {
            let deadline = since + startup_timeout;
            if now >= deadline {
                return TimeoutEvaluation {
                    should_stop: false,
                    stop_reason: None,
                    mark_failed: true,
                    failure_reason: Some(format!(
                        "Workspace failed to become Ready within startupTimeout ({})",
                        tpl.spec.lifecycle.startup_timeout
                    )),
                    next_idle_shutdown_at: None,
                    requeue_after: default_requeue,
                };
            }
            let remaining = (deadline - now)
                .to_std()
                .unwrap_or(default_requeue)
                .min(default_requeue);
            return TimeoutEvaluation {
                should_stop: false,
                stop_reason: None,
                mark_failed: false,
                failure_reason: None,
                next_idle_shutdown_at: None,
                requeue_after: remaining.max(std::time::Duration::from_secs(2)),
            };
        }
    }

    // Enforce maxDuration once started
    if let Some(started_at) = status.and_then(|s| s.started_at) {
        let max_deadline = started_at + max_duration;
        if now >= max_deadline {
            return TimeoutEvaluation {
                should_stop: true,
                stop_reason: Some(format!(
                    "Workspace exceeded maxDuration ({})",
                    tpl.spec.lifecycle.max_duration
                )),
                mark_failed: false,
                failure_reason: None,
                next_idle_shutdown_at: None,
                requeue_after: std::time::Duration::from_secs(5),
            };
        }
    }

    let active_connections = status.map_or(0, |s| {
        if s.proxy_connections.is_empty() {
            s.active_connections
        } else {
            s.proxy_connections.values().copied().sum()
        }
    });
    if active_connections > 0 {
        return TimeoutEvaluation {
            should_stop: false,
            stop_reason: None,
            mark_failed: false,
            failure_reason: None,
            next_idle_shutdown_at: None,
            requeue_after: default_requeue,
        };
    }

    // No active connections: compute idle deadline from lastActivityAt, startedAt, or now.
    let anchor = status
        .and_then(|s| s.last_activity_at)
        .max(status.and_then(|s| s.started_at))
        .unwrap_or(now);

    let computed_deadline = anchor + idle_timeout;
    let effective_deadline = match status.and_then(|s| s.idle_shutdown_at) {
        Some(existing) if existing > computed_deadline => existing,
        _ => computed_deadline,
    };

    if now >= effective_deadline {
        return TimeoutEvaluation {
            should_stop: true,
            stop_reason: Some(format!(
                "Workspace idle timeout ({}) expired with 0 active connections",
                tpl.spec.lifecycle.idle_timeout
            )),
            mark_failed: false,
            failure_reason: None,
            next_idle_shutdown_at: Some(effective_deadline),
            requeue_after: std::time::Duration::from_secs(5),
        };
    }

    let remaining = (effective_deadline - now)
        .to_std()
        .unwrap_or(default_requeue)
        .min(default_requeue);

    TimeoutEvaluation {
        should_stop: false,
        stop_reason: None,
        mark_failed: false,
        failure_reason: None,
        next_idle_shutdown_at: Some(effective_deadline),
        requeue_after: remaining.max(std::time::Duration::from_secs(2)),
    }
}

/// Builds a standard Ready condition reflecting the current phase and optional reason/message.
#[must_use]
pub fn ready_condition(
    phase: WorkspacePhase,
    reason: impl Into<String>,
    message: impl Into<String>,
    now: DateTime<Utc>,
    previous: Option<&WorkspaceStatus>,
) -> WorkspaceCondition {
    let status_str = if phase == WorkspacePhase::Ready {
        "True"
    } else {
        "False"
    }
    .to_string();

    let prev_cond = previous.and_then(|s| s.conditions.iter().find(|c| c.type_ == "Ready"));
    let transition_time = match prev_cond {
        Some(c) if c.status == status_str => c.last_transition_time.or(Some(now)),
        _ => Some(now),
    };

    WorkspaceCondition {
        type_: "Ready".to_string(),
        status: status_str,
        reason: Some(reason.into()),
        message: Some(message.into()),
        last_transition_time: transition_time,
    }
}
