use std::collections::BTreeMap;

use k8s_openapi::api::core::v1::{Node, Pod};
use keto_core::{TolerationSpec, WorkspaceTemplate, parse_bytes, parse_cpu_millicores};
use serde::{Deserialize, Serialize};

/// Live capacity breakdown for a single Kubernetes node.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NodeCapacity {
    pub name: String,
    pub ready: bool,
    pub cpu_allocatable_millicores: u64,
    pub cpu_requested_millicores: u64,
    pub memory_allocatable_bytes: u64,
    pub memory_requested_bytes: u64,
    pub gpu_allocatable: BTreeMap<String, u32>,
    pub gpu_allocated: BTreeMap<String, u32>,
    pub labels: BTreeMap<String, String>,
    pub taints: Vec<NodeTaintSummary>,
}

/// Simplified `NoSchedule` taint summary used to match template tolerations.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NodeTaintSummary {
    pub key: String,
    pub value: Option<String>,
    pub effect: String,
}

/// Aggregated GPU resource slot availability across Ready cluster nodes.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GpuSummary {
    pub resource_name: String,
    pub total: u32,
    pub allocated: u32,
    pub available: u32,
}

/// Live cluster compute and GPU capacity summary.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClusterCapacity {
    pub nodes: Vec<NodeCapacity>,
    pub ready_nodes: usize,
    pub total_cpu_millicores: u64,
    pub requested_cpu_millicores: u64,
    pub total_memory_bytes: u64,
    pub requested_memory_bytes: u64,
    pub gpus: Vec<GpuSummary>,
}

/// Catalog availability badge computed from live cluster state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub enum TemplateAvailabilityStatus {
    Available,
    Busy,
    NodeOffline,
}

/// Live cluster availability details attached to each catalog template.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TemplateAvailability {
    pub status: TemplateAvailabilityStatus,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub free_gpus: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub total_gpus: Option<u32>,
}

/// Aggregates cluster node allocatables and running Pod resource requests.
#[must_use]
pub fn compute_cluster_capacity(nodes: &[Node], pods: &[Pod]) -> ClusterCapacity {
    let mut node_map: BTreeMap<String, NodeCapacity> = BTreeMap::new();

    for node in nodes {
        let Some(name) = node.metadata.name.clone() else {
            continue;
        };
        let ready = is_node_ready(node);
        let unschedulable = node
            .spec
            .as_ref()
            .and_then(|s| s.unschedulable)
            .unwrap_or(false);

        let allocatable = node.status.as_ref().and_then(|s| s.allocatable.as_ref());

        let cpu_alloc = allocatable
            .and_then(|m| m.get("cpu"))
            .and_then(|q| parse_cpu_millicores(&q.0).ok())
            .unwrap_or(0);
        let mem_alloc = allocatable
            .and_then(|m| m.get("memory"))
            .and_then(|q| parse_bytes(&q.0).ok())
            .unwrap_or(0);

        let mut gpu_allocatable = BTreeMap::new();
        if let Some(alloc) = allocatable {
            for (res, qty) in alloc {
                if is_gpu_resource(res)
                    && let Ok(count) = qty.0.trim().parse::<u32>()
                    && count > 0
                {
                    gpu_allocatable.insert(res.clone(), count);
                }
            }
        }

        let taints = node
            .spec
            .as_ref()
            .and_then(|s| s.taints.as_ref())
            .map_or_default(|ts| {
                ts.iter()
                    .map(|t| NodeTaintSummary {
                        key: t.key.clone(),
                        value: t.value.clone(),
                        effect: t.effect.clone(),
                    })
                    .collect()
            });

        let labels = node.metadata.labels.clone().unwrap_or_default();

        node_map.insert(
            name.clone(),
            NodeCapacity {
                name,
                ready: ready && !unschedulable,
                cpu_allocatable_millicores: cpu_alloc,
                cpu_requested_millicores: 0,
                memory_allocatable_bytes: mem_alloc,
                memory_requested_bytes: 0,
                gpu_allocatable,
                gpu_allocated: BTreeMap::new(),
                labels,
                taints,
            },
        );
    }

    for pod in pods {
        let phase = pod
            .status
            .as_ref()
            .and_then(|s| s.phase.as_deref())
            .unwrap_or("Pending");
        if matches!(phase, "Succeeded" | "Failed") {
            continue;
        }
        let Some(spec) = pod.spec.as_ref() else {
            continue;
        };
        let Some(node_name) = spec.node_name.as_deref() else {
            continue;
        };
        let Some(node_cap) = node_map.get_mut(node_name) else {
            continue;
        };

        let mut cpu_sum = 0_u64;
        let mut mem_sum = 0_u64;
        let mut gpu_sum: BTreeMap<String, u32> = BTreeMap::new();
        for container in &spec.containers {
            let Some(reqs) = container
                .resources
                .as_ref()
                .and_then(|r| r.requests.as_ref())
            else {
                continue;
            };
            if let Some(cpu) = reqs.get("cpu") {
                cpu_sum = cpu_sum.saturating_add(parse_cpu_millicores(&cpu.0).unwrap_or(0));
            }
            if let Some(mem) = reqs.get("memory") {
                mem_sum = mem_sum.saturating_add(parse_bytes(&mem.0).unwrap_or(0));
            }
            for (res, qty) in reqs {
                if is_gpu_resource(res)
                    && let Ok(count) = qty.0.trim().parse::<u32>()
                {
                    *gpu_sum.entry(res.clone()).or_insert(0) += count;
                }
            }
        }

        let mut init_cpu_max = 0_u64;
        let mut init_mem_max = 0_u64;
        let mut init_gpu_max: BTreeMap<String, u32> = BTreeMap::new();
        if let Some(init_containers) = spec.init_containers.as_ref() {
            for container in init_containers {
                let Some(reqs) = container
                    .resources
                    .as_ref()
                    .and_then(|r| r.requests.as_ref())
                else {
                    continue;
                };
                if let Some(cpu) = reqs.get("cpu") {
                    init_cpu_max = init_cpu_max.max(parse_cpu_millicores(&cpu.0).unwrap_or(0));
                }
                if let Some(mem) = reqs.get("memory") {
                    init_mem_max = init_mem_max.max(parse_bytes(&mem.0).unwrap_or(0));
                }
                for (res, qty) in reqs {
                    if is_gpu_resource(res)
                        && let Ok(count) = qty.0.trim().parse::<u32>()
                    {
                        let e = init_gpu_max.entry(res.clone()).or_insert(0);
                        *e = (*e).max(count);
                    }
                }
            }
        }

        node_cap.cpu_requested_millicores = node_cap
            .cpu_requested_millicores
            .saturating_add(cpu_sum.max(init_cpu_max));
        node_cap.memory_requested_bytes = node_cap
            .memory_requested_bytes
            .saturating_add(mem_sum.max(init_mem_max));
        for (res, val) in gpu_sum {
            let effective = val.max(init_gpu_max.remove(&res).unwrap_or(0));
            *node_cap.gpu_allocated.entry(res).or_insert(0) += effective;
        }
        for (res, val) in init_gpu_max {
            *node_cap.gpu_allocated.entry(res).or_insert(0) += val;
        }
    }

    let mut summary = ClusterCapacity::default();
    let mut gpu_totals: BTreeMap<String, (u32, u32)> = BTreeMap::new();

    for node_cap in node_map.into_values() {
        if node_cap.ready {
            summary.ready_nodes += 1;
            summary.total_cpu_millicores = summary
                .total_cpu_millicores
                .saturating_add(node_cap.cpu_allocatable_millicores);
            summary.requested_cpu_millicores = summary
                .requested_cpu_millicores
                .saturating_add(node_cap.cpu_requested_millicores);
            summary.total_memory_bytes = summary
                .total_memory_bytes
                .saturating_add(node_cap.memory_allocatable_bytes);
            summary.requested_memory_bytes = summary
                .requested_memory_bytes
                .saturating_add(node_cap.memory_requested_bytes);

            for (res, total) in &node_cap.gpu_allocatable {
                let used = node_cap.gpu_allocated.get(res).copied().unwrap_or(0);
                let entry = gpu_totals.entry(res.clone()).or_insert((0, 0));
                entry.0 = entry.0.saturating_add(*total);
                entry.1 = entry.1.saturating_add(used.min(*total));
            }
        }
        summary.nodes.push(node_cap);
    }

    summary.gpus = gpu_totals
        .into_iter()
        .map(|(resource_name, (total, allocated))| GpuSummary {
            resource_name,
            total,
            allocated,
            available: total.saturating_sub(allocated),
        })
        .collect();

    summary
}

/// Evaluates live catalog availability (`Available | Busy | NodeOffline`) for a template.
#[must_use]
pub fn compute_template_availability(
    tpl: &WorkspaceTemplate,
    capacity: &ClusterCapacity,
) -> TemplateAvailability {
    if capacity.nodes.is_empty() {
        return TemplateAvailability {
            status: TemplateAvailabilityStatus::Available,
            reason: None,
            free_gpus: None,
            total_gpus: None,
        };
    }

    let req_cpu = parse_cpu_millicores(&tpl.spec.resources.requests.cpu).unwrap_or(0);
    let req_mem = parse_bytes(&tpl.spec.resources.requests.memory).unwrap_or(0);

    let matching_nodes: Vec<&NodeCapacity> = capacity
        .nodes
        .iter()
        .filter(|n| {
            tpl.spec
                .resources
                .node_selector
                .iter()
                .all(|(k, v)| n.labels.get(k) == Some(v))
                && node_tolerated(n, &tpl.spec.resources.tolerations)
                && match &tpl.spec.resources.gpu {
                    Some(gpu) if gpu.count > 0 => {
                        n.gpu_allocatable
                            .get(&gpu.resource_name)
                            .copied()
                            .unwrap_or(0)
                            >= gpu.count
                    }
                    _ => true,
                }
        })
        .collect();

    let ready_matching: Vec<&NodeCapacity> =
        matching_nodes.into_iter().filter(|n| n.ready).collect();

    if ready_matching.is_empty() {
        return TemplateAvailability {
            status: TemplateAvailabilityStatus::NodeOffline,
            reason: Some("No matching Ready cluster node available".to_string()),
            free_gpus: tpl.spec.resources.gpu.as_ref().map(|_| 0),
            total_gpus: tpl.spec.resources.gpu.as_ref().map(|_| 0),
        };
    }

    if let Some(ref gpu) = tpl.spec.resources.gpu
        && gpu.count > 0
    {
        let mut total_gpus = 0u32;
        let mut free_gpus = 0u32;
        let mut can_schedule = false;

        for node in &ready_matching {
            let total = node
                .gpu_allocatable
                .get(&gpu.resource_name)
                .copied()
                .unwrap_or(0);
            let used = node
                .gpu_allocated
                .get(&gpu.resource_name)
                .copied()
                .unwrap_or(0);
            let free = total.saturating_sub(used);
            total_gpus = total_gpus.saturating_add(total);
            free_gpus = free_gpus.saturating_add(free);

            let cpu_free = node
                .cpu_allocatable_millicores
                .saturating_sub(node.cpu_requested_millicores);
            let mem_free = node
                .memory_allocatable_bytes
                .saturating_sub(node.memory_requested_bytes);
            if free >= gpu.count && cpu_free >= req_cpu && mem_free >= req_mem {
                can_schedule = true;
            }
        }

        if !can_schedule {
            return TemplateAvailability {
                status: TemplateAvailabilityStatus::Busy,
                reason: Some(format!(
                    "All matching GPU slots ({}) are currently occupied",
                    gpu.resource_name
                )),
                free_gpus: Some(free_gpus),
                total_gpus: Some(total_gpus),
            };
        }

        return TemplateAvailability {
            status: TemplateAvailabilityStatus::Available,
            reason: None,
            free_gpus: Some(free_gpus),
            total_gpus: Some(total_gpus),
        };
    }

    let fits_anywhere = ready_matching.iter().any(|node| {
        let cpu_free = node
            .cpu_allocatable_millicores
            .saturating_sub(node.cpu_requested_millicores);
        let mem_free = node
            .memory_allocatable_bytes
            .saturating_sub(node.memory_requested_bytes);
        cpu_free >= req_cpu && mem_free >= req_mem
    });

    if !fits_anywhere {
        return TemplateAvailability {
            status: TemplateAvailabilityStatus::Busy,
            reason: Some("Insufficient free CPU or memory on Ready nodes".to_string()),
            free_gpus: None,
            total_gpus: None,
        };
    }

    TemplateAvailability {
        status: TemplateAvailabilityStatus::Available,
        reason: None,
        free_gpus: None,
        total_gpus: None,
    }
}

fn is_node_ready(node: &Node) -> bool {
    node.status
        .as_ref()
        .and_then(|s| s.conditions.as_ref())
        .is_some_and(|conds| {
            conds
                .iter()
                .any(|c| c.type_ == "Ready" && c.status == "True")
        })
}

fn is_gpu_resource(resource_name: &str) -> bool {
    resource_name.contains("gpu")
        || resource_name.starts_with("gpu.intel.com/")
        || resource_name.starts_with("nvidia.com/")
        || resource_name.starts_with("amd.com/")
}

fn node_tolerated(node: &NodeCapacity, tolerations: &[TolerationSpec]) -> bool {
    for taint in &node.taints {
        if taint.effect != "NoSchedule" && taint.effect != "NoExecute" {
            continue;
        }
        let tolerated = tolerations.iter().any(|tol| {
            let effect_matches = tol.effect.as_deref().is_none_or(|e| e == taint.effect);
            if !effect_matches {
                return false;
            }
            match tol.operator.as_deref().unwrap_or("Equal") {
                "Exists" => tol.key.as_deref().is_none_or(|k| k == taint.key),
                _ => {
                    tol.key.as_deref() == Some(taint.key.as_str())
                        && tol.value.as_deref() == taint.value.as_deref()
                }
            }
        });
        if !tolerated {
            return false;
        }
    }
    true
}
