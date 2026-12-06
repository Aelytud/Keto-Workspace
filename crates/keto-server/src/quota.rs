use std::collections::{BTreeMap, HashSet};

use keto_core::{
    DesiredState, PersistenceMode, QuotaLimits, QuotaScopeType, Workspace, WorkspacePhase,
    WorkspaceQuota, WorkspaceTemplate, parse_bytes, parse_cpu_millicores,
};
use kronos_auth::Principal;
use metrics::counter;
use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Error returned when a workspace launch violates an active `WorkspaceQuota`.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum QuotaError {
    #[error("quota exceeded ({limit}): {message}")]
    Exceeded {
        limit: &'static str,
        message: String,
    },
}

/// Effective quota resolved via `User > Group > Default` precedence.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResolvedQuota {
    pub policy_names: Vec<String>,
    pub scope_type: QuotaScopeType,
    pub limits: QuotaLimits,
}

/// Current resource consumption computed across a user's workspaces.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QuotaUsage {
    pub concurrent_workspaces: u32,
    pub persistent_workspaces: u32,
    pub total_cpu_millicores: u64,
    pub total_memory_bytes: u64,
    pub total_gpu: u32,
    pub total_storage_bytes: u64,
}

/// Combined quota summary exposed to `keto-web`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QuotaSummary {
    pub effective: Option<ResolvedQuota>,
    pub usage: QuotaUsage,
}

/// Resolves the effective quota for `principal` using strict precedence `User > Group > Default`.
///
/// When multiple `Group` quotas match a user's groups, the highest limit per field applies so
/// granting an additional elevated group never accidentally reduces limits.
#[must_use]
pub fn resolve_effective_quota(
    principal: &Principal,
    quotas: &[WorkspaceQuota],
) -> Option<ResolvedQuota> {
    let mut user_matches = Vec::new();
    let mut group_matches = Vec::new();
    let mut default_matches = Vec::new();

    for q in quotas {
        match q.spec.scope.scope_type {
            QuotaScopeType::User => {
                if q.spec
                    .scope
                    .subject
                    .as_deref()
                    .is_some_and(|s| s == principal.username || s == principal.subject)
                {
                    user_matches.push(q);
                }
            }
            QuotaScopeType::Group => {
                if q.spec
                    .scope
                    .subject
                    .as_deref()
                    .is_some_and(|s| principal.groups.iter().any(|g| g == s))
                {
                    group_matches.push(q);
                }
            }
            QuotaScopeType::Default => {
                default_matches.push(q);
            }
        }
    }

    if !user_matches.is_empty() {
        return Some(merge_quotas(QuotaScopeType::User, &user_matches));
    }
    if !group_matches.is_empty() {
        return Some(merge_quotas(QuotaScopeType::Group, &group_matches));
    }
    if !default_matches.is_empty() {
        return Some(merge_quotas(QuotaScopeType::Default, &default_matches));
    }

    None
}

fn merge_quotas(scope_type: QuotaScopeType, items: &[&WorkspaceQuota]) -> ResolvedQuota {
    let mut policy_names = Vec::with_capacity(items.len());
    let mut merged = QuotaLimits::default();

    for q in items {
        if let Some(name) = q.metadata.name.clone() {
            policy_names.push(name);
        }
        let l = &q.spec.limits;
        merged.max_concurrent_workspaces = max_opt_u32(
            merged.max_concurrent_workspaces,
            l.max_concurrent_workspaces,
        );
        merged.max_persistent_workspaces = max_opt_u32(
            merged.max_persistent_workspaces,
            l.max_persistent_workspaces,
        );
        merged.max_total_gpu = max_opt_u32(merged.max_total_gpu, l.max_total_gpu);
        merged.max_total_cpu = max_opt_cpu(merged.max_total_cpu.take(), l.max_total_cpu.as_deref());
        merged.max_total_memory = max_opt_bytes(
            merged.max_total_memory.take(),
            l.max_total_memory.as_deref(),
        );
        merged.max_total_storage = max_opt_bytes(
            merged.max_total_storage.take(),
            l.max_total_storage.as_deref(),
        );
    }

    ResolvedQuota {
        policy_names,
        scope_type,
        limits: merged,
    }
}

fn max_opt_u32(a: Option<u32>, b: Option<u32>) -> Option<u32> {
    match (a, b) {
        (Some(x), Some(y)) => Some(x.max(y)),
        (Some(x), None) | (None, Some(x)) => Some(x),
        (None, None) => None,
    }
}

fn max_opt_cpu(a: Option<String>, b: Option<&str>) -> Option<String> {
    match (a, b) {
        (Some(x), Some(y)) => {
            let xm = parse_cpu_millicores(&x).unwrap_or(0);
            let ym = parse_cpu_millicores(y).unwrap_or(0);
            if ym > xm {
                Some(y.to_string())
            } else {
                Some(x)
            }
        }
        (Some(x), None) => Some(x),
        (None, Some(y)) => Some(y.to_string()),
        (None, None) => None,
    }
}

fn max_opt_bytes(a: Option<String>, b: Option<&str>) -> Option<String> {
    match (a, b) {
        (Some(x), Some(y)) => {
            let xb = parse_bytes(&x).unwrap_or(0);
            let yb = parse_bytes(y).unwrap_or(0);
            if yb > xb {
                Some(y.to_string())
            } else {
                Some(x)
            }
        }
        (Some(x), None) => Some(x),
        (None, Some(y)) => Some(y.to_string()),
        (None, None) => None,
    }
}

/// Computes current active and persistent resource usage for `principal`.
#[must_use]
pub fn evaluate_quota_usage(
    principal: &Principal,
    workspaces: &[Workspace],
    templates: &BTreeMap<String, WorkspaceTemplate>,
) -> QuotaUsage {
    let mut usage = QuotaUsage::default();
    let mut seen_pvcs = HashSet::new();

    for ws in workspaces {
        let is_owner =
            ws.spec.owner.uid == principal.subject || ws.spec.owner.username == principal.username;
        if !is_owner {
            continue;
        }

        let tpl = templates.get(&ws.spec.template_ref);
        let phase = ws.status.as_ref().map(|s| s.phase);
        let is_active = ws.spec.desired_state == DesiredState::Running
            && !matches!(
                phase,
                Some(WorkspacePhase::Stopped | WorkspacePhase::Failed)
            );

        if is_active {
            usage.concurrent_workspaces = usage.concurrent_workspaces.saturating_add(1);
            if let Some(t) = tpl {
                usage.total_cpu_millicores = usage.total_cpu_millicores.saturating_add(
                    parse_cpu_millicores(&t.spec.resources.limits.cpu).unwrap_or(0),
                );
                usage.total_memory_bytes = usage
                    .total_memory_bytes
                    .saturating_add(parse_bytes(&t.spec.resources.limits.memory).unwrap_or(0));
                if let Some(ref gpu) = t.spec.resources.gpu {
                    usage.total_gpu = usage.total_gpu.saturating_add(gpu.count);
                }
            }
        }

        if !ws.spec.ephemeral {
            let pvc_key = ws
                .spec
                .pvc_name
                .clone()
                .or_else(|| ws.metadata.name.clone())
                .unwrap_or_default();
            if seen_pvcs.insert(pvc_key) {
                usage.persistent_workspaces = usage.persistent_workspaces.saturating_add(1);
                if let Some(t) = tpl {
                    usage.total_storage_bytes = usage
                        .total_storage_bytes
                        .saturating_add(parse_bytes(&t.spec.persistence.size).unwrap_or(0));
                }
            }
        }
    }

    usage
}

/// Validates whether launching `template` fits inside `resolved_quota` given `usage`.
pub fn check_launch_quota(
    template: &WorkspaceTemplate,
    is_new_persistent_pvc: bool,
    usage: &QuotaUsage,
    resolved_quota: Option<&ResolvedQuota>,
) -> Result<(), QuotaError> {
    let Some(quota) = resolved_quota else {
        return Ok(());
    };
    let limits = &quota.limits;

    if let Some(max_ws) = limits.max_concurrent_workspaces
        && usage.concurrent_workspaces + 1 > max_ws
    {
        return reject(
            "maxConcurrentWorkspaces",
            format!(
                "Concurrent workspace limit reached ({}/{})",
                usage.concurrent_workspaces, max_ws
            ),
        );
    }

    let wants_persistent =
        template.spec.persistence.mode == PersistenceMode::Persistent && is_new_persistent_pvc;
    if wants_persistent
        && let Some(max_pers) = limits.max_persistent_workspaces
        && usage.persistent_workspaces + 1 > max_pers
    {
        return reject(
            "maxPersistentWorkspaces",
            format!(
                "Persistent workspace limit reached ({}/{})",
                usage.persistent_workspaces, max_pers
            ),
        );
    }

    if let Some(ref max_cpu_str) = limits.max_total_cpu {
        let max_cpu = parse_cpu_millicores(max_cpu_str).unwrap_or(u64::MAX);
        let add_cpu = parse_cpu_millicores(&template.spec.resources.limits.cpu).unwrap_or(0);
        if usage.total_cpu_millicores.saturating_add(add_cpu) > max_cpu {
            return reject(
                "maxTotalCpu",
                format!(
                    "CPU quota exceeded: requested {}m + {}m > limit {}",
                    usage.total_cpu_millicores, add_cpu, max_cpu_str
                ),
            );
        }
    }

    if let Some(ref max_mem_str) = limits.max_total_memory {
        let max_mem = parse_bytes(max_mem_str).unwrap_or(u64::MAX);
        let add_mem = parse_bytes(&template.spec.resources.limits.memory).unwrap_or(0);
        if usage.total_memory_bytes.saturating_add(add_mem) > max_mem {
            return reject(
                "maxTotalMemory",
                format!("Memory quota exceeded: limit is {max_mem_str}"),
            );
        }
    }

    if let Some(max_gpu) = limits.max_total_gpu {
        let add_gpu = template.spec.resources.gpu.as_ref().map_or(0, |g| g.count);
        if add_gpu > 0 && usage.total_gpu.saturating_add(add_gpu) > max_gpu {
            return reject(
                "maxTotalGpu",
                format!(
                    "GPU quota exceeded: {}/{} GPUs already allocated",
                    usage.total_gpu, max_gpu
                ),
            );
        }
    }

    if wants_persistent && let Some(ref max_storage_str) = limits.max_total_storage {
        let max_storage = parse_bytes(max_storage_str).unwrap_or(u64::MAX);
        let add_storage = parse_bytes(&template.spec.persistence.size).unwrap_or(0);
        if usage.total_storage_bytes.saturating_add(add_storage) > max_storage {
            return reject(
                "maxTotalStorage",
                format!("Persistent storage quota exceeded: limit is {max_storage_str}"),
            );
        }
    }

    Ok(())
}

fn reject(limit: &'static str, message: String) -> Result<(), QuotaError> {
    counter!("keto_quota_rejections_total", "limit" => limit).increment(1);
    Err(QuotaError::Exceeded { limit, message })
}
