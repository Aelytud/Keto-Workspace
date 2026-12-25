use std::collections::BTreeMap;
use std::net::IpAddr;

use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use k8s_openapi::apimachinery::pkg::apis::meta::v1::ObjectMeta;
use keto_core::{
    DesiredState, GitOpsInfo, PersistenceMode, WorkspaceNetworkPolicy, WorkspaceNetworkPolicySpec,
    WorkspaceQuota, WorkspaceQuotaSpec, WorkspaceTemplate, WorkspaceTemplateSpec,
    detect_gitops_manager, is_valid_dns_label, parse_bytes, parse_cpu_millicores, parse_duration,
    sanitize_k8s_name,
};
use kronos_auth::Principal;
use serde::{Deserialize, Serialize};

use crate::capacity::{ClusterCapacity, compute_cluster_capacity};
use crate::routes::user::WorkspaceDto;
use crate::routes::{ServerState, compute_workspace_dto};
use crate::template_access::TemplateAccessPolicy;
use kronos_http::ApiError;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CrdKind {
    Templates,
    Quotas,
    NetworkPolicies,
}

impl CrdKind {
    fn parse(raw: &str) -> Result<Self, ApiError> {
        match raw {
            "templates" => Ok(Self::Templates),
            "quotas" => Ok(Self::Quotas),
            "network-policies" => Ok(Self::NetworkPolicies),
            _ => Err(ApiError::bad_request(format!(
                "Unsupported CRD kind '{raw}'; expected templates, quotas, or network-policies"
            ))),
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CrdEntryDto {
    pub kind: String,
    pub name: String,
    pub namespace: String,
    pub gitops: GitOpsInfo,
    pub raw_yaml: String,
    pub object: serde_json::Value,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpsertCrdRequest {
    pub yaml: Option<String>,
    pub object: Option<serde_json::Value>,
}

fn require_perm(principal: &Principal, perm: &str) -> Result<(), ApiError> {
    if principal.is_admin() || principal.has_permission(perm) {
        return Ok(());
    }
    Err(ApiError::forbidden(format!("Missing permission '{perm}'")))
}

fn require_any_perm(principal: &Principal, perms: &[&str]) -> Result<(), ApiError> {
    if principal.is_admin() || principal.has_any_permission(perms) {
        return Ok(());
    }
    Err(ApiError::forbidden(format!(
        "Requires one of: {}",
        perms.join(", ")
    )))
}

fn require_crd_manage(principal: &Principal, kind: CrdKind) -> Result<(), ApiError> {
    match kind {
        CrdKind::Templates => require_perm(principal, "templates.manage"),
        CrdKind::Quotas => require_perm(principal, "quotas.manage"),
        CrdKind::NetworkPolicies => require_perm(principal, "network_policies.manage"),
    }
}

/// `GET /api/v1/admin/workspaces` – Lists all workspaces across all users.
pub async fn list_all_workspaces(
    State(state): State<ServerState>,
    principal: Principal,
) -> Result<Json<Vec<WorkspaceDto>>, ApiError> {
    require_perm(&principal, "workspaces.manage")?;

    let templates: BTreeMap<String, WorkspaceTemplate> = state
        .store
        .list_templates()
        .await?
        .into_iter()
        .filter_map(|t| t.metadata.name.clone().map(|n| (n, t)))
        .collect();

    let mut workspaces = state.store.list_workspaces().await?;
    workspaces.sort_by(|a, b| a.metadata.name.cmp(&b.metadata.name));

    let items = workspaces
        .into_iter()
        .map(|ws| {
            let tpl = templates.get(&ws.spec.template_ref);
            compute_workspace_dto(&state.config, &ws, tpl, None, None, None)
        })
        .collect();

    Ok(Json(items))
}

/// `DELETE /api/v1/admin/workspaces/:id` – Deletes any user's workspace (bypassing owner check).
pub async fn delete_any_workspace(
    State(state): State<ServerState>,
    principal: Principal,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    require_perm(&principal, "workspaces.manage")?;
    let _ws = state
        .store
        .get_workspace(&id)
        .await?
        .ok_or_else(|| ApiError::not_found(format!("Workspace '{id}' not found")))?;
    state.owner_tokens.remove(&id);
    state.store.delete_workspace(&id).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// `POST /api/v1/admin/workspaces/:id/force-stop` – Immediately stops any user's workspace.
pub async fn force_stop_workspace(
    State(state): State<ServerState>,
    principal: Principal,
    Path(id): Path<String>,
) -> Result<Json<WorkspaceDto>, ApiError> {
    require_perm(&principal, "workspaces.manage")?;

    let ws = state
        .store
        .get_workspace(&id)
        .await?
        .ok_or_else(|| ApiError::not_found(format!("Workspace '{id}' not found")))?;
    let updated = state
        .store
        .set_desired_state(&id, DesiredState::Stopped, None, None)
        .await?;
    state.owner_tokens.remove(&id);
    let tpl = state.store.get_template(&ws.spec.template_ref).await?;

    Ok(Json(compute_workspace_dto(
        &state.config,
        &updated,
        tpl.as_ref(),
        None,
        None,
        None,
    )))
}

/// `GET /api/v1/admin/capacity` – Returns live cluster CPU, memory, and GPU node utilization.
pub async fn get_cluster_capacity(
    State(state): State<ServerState>,
    principal: Principal,
) -> Result<Json<ClusterCapacity>, ApiError> {
    require_perm(&principal, "capacity.read")?;

    let nodes = state.store.list_nodes().await?;
    let pods = state.store.list_workspace_pods().await?;
    Ok(Json(compute_cluster_capacity(&nodes, &pods)))
}

/// `GET /api/v1/admin/crds/:kind` – Lists all CRDs of `kind` with `GitOps` status and raw YAML.
pub async fn list_crds(
    State(state): State<ServerState>,
    principal: Principal,
    Path(kind_raw): Path<String>,
) -> Result<Json<Vec<CrdEntryDto>>, ApiError> {
    let kind = CrdKind::parse(&kind_raw)?;
    match kind {
        CrdKind::Templates => {
            require_any_perm(&principal, &["templates.read", "templates.manage"])?;
        }
        CrdKind::Quotas => require_any_perm(&principal, &["quotas.read", "quotas.manage"])?,
        CrdKind::NetworkPolicies => {
            require_any_perm(
                &principal,
                &["network_policies.read", "network_policies.manage"],
            )?;
        }
    }
    let sys_ns = &state.config.kubernetes.system_namespace;

    let items = match kind {
        CrdKind::Templates => state
            .store
            .list_templates()
            .await?
            .into_iter()
            .map(|obj| serialize_crd_dto("WorkspaceTemplate", &obj.metadata, &obj, sys_ns))
            .collect::<Result<Vec<_>, _>>()?,
        CrdKind::Quotas => state
            .store
            .list_quotas()
            .await?
            .into_iter()
            .map(|obj| serialize_crd_dto("WorkspaceQuota", &obj.metadata, &obj, sys_ns))
            .collect::<Result<Vec<_>, _>>()?,
        CrdKind::NetworkPolicies => state
            .store
            .list_network_policies()
            .await?
            .into_iter()
            .map(|obj| serialize_crd_dto("WorkspaceNetworkPolicy", &obj.metadata, &obj, sys_ns))
            .collect::<Result<Vec<_>, _>>()?,
    };

    Ok(Json(items))
}

/// `GET /api/v1/admin/crds/:kind/:name` – Returns a single CRD entry by kind and name.
pub async fn get_crd(
    State(state): State<ServerState>,
    principal: Principal,
    Path((kind_raw, name)): Path<(String, String)>,
) -> Result<Json<CrdEntryDto>, ApiError> {
    let kind = CrdKind::parse(&kind_raw)?;
    match kind {
        CrdKind::Templates => {
            require_any_perm(&principal, &["templates.read", "templates.manage"])?;
        }
        CrdKind::Quotas => require_any_perm(&principal, &["quotas.read", "quotas.manage"])?,
        CrdKind::NetworkPolicies => {
            require_any_perm(
                &principal,
                &["network_policies.read", "network_policies.manage"],
            )?;
        }
    }
    let sys_ns = &state.config.kubernetes.system_namespace;

    let dto = match kind {
        CrdKind::Templates => {
            let obj = state.store.get_template(&name).await?.ok_or_else(|| {
                ApiError::not_found(format!("WorkspaceTemplate '{name}' not found"))
            })?;
            serialize_crd_dto("WorkspaceTemplate", &obj.metadata, &obj, sys_ns)?
        }
        CrdKind::Quotas => {
            let obj =
                state.store.get_quota(&name).await?.ok_or_else(|| {
                    ApiError::not_found(format!("WorkspaceQuota '{name}' not found"))
                })?;
            serialize_crd_dto("WorkspaceQuota", &obj.metadata, &obj, sys_ns)?
        }
        CrdKind::NetworkPolicies => {
            let obj = state
                .store
                .get_network_policy(&name)
                .await?
                .ok_or_else(|| {
                    ApiError::not_found(format!("WorkspaceNetworkPolicy '{name}' not found"))
                })?;
            serialize_crd_dto("WorkspaceNetworkPolicy", &obj.metadata, &obj, sys_ns)?
        }
    };

    Ok(Json(dto))
}

/// `POST /api/v1/admin/crds/:kind` – Creates or updates a CRD from JSON or YAML (blocked if GitOps-managed).
pub async fn create_crd(
    State(state): State<ServerState>,
    principal: Principal,
    Path(kind_raw): Path<String>,
    Json(req): Json<UpsertCrdRequest>,
) -> Result<(StatusCode, Json<CrdEntryDto>), ApiError> {
    let kind = CrdKind::parse(&kind_raw)?;
    require_crd_manage(&principal, kind)?;
    let dto = upsert_crd_inner(&state, kind, None, req).await?;
    Ok((StatusCode::CREATED, Json(dto)))
}

/// `PUT /api/v1/admin/crds/:kind/:name` – Updates a CRD by name (returns `409 Conflict` if GitOps-managed).
pub async fn update_crd(
    State(state): State<ServerState>,
    principal: Principal,
    Path((kind_raw, name)): Path<(String, String)>,
    Json(req): Json<UpsertCrdRequest>,
) -> Result<Json<CrdEntryDto>, ApiError> {
    let kind = CrdKind::parse(&kind_raw)?;
    require_crd_manage(&principal, kind)?;
    let dto = upsert_crd_inner(&state, kind, Some(&name), req).await?;
    Ok(Json(dto))
}

/// `DELETE /api/v1/admin/crds/:kind/:name` – Deletes a CRD (returns `409 Conflict` if GitOps-managed).
pub async fn delete_crd(
    State(state): State<ServerState>,
    principal: Principal,
    Path((kind_raw, name)): Path<(String, String)>,
) -> Result<StatusCode, ApiError> {
    let kind = CrdKind::parse(&kind_raw)?;
    require_crd_manage(&principal, kind)?;

    match kind {
        CrdKind::Templates => {
            if let Some(existing) = state.store.get_template(&name).await? {
                ensure_not_gitops(&existing.metadata)?;
            }
            state.store.delete_template(&name).await?;
        }
        CrdKind::Quotas => {
            if let Some(existing) = state.store.get_quota(&name).await? {
                ensure_not_gitops(&existing.metadata)?;
            }
            state.store.delete_quota(&name).await?;
        }
        CrdKind::NetworkPolicies => {
            if let Some(existing) = state.store.get_network_policy(&name).await? {
                ensure_not_gitops(&existing.metadata)?;
            }
            state.store.delete_network_policy(&name).await?;
        }
    }

    Ok(StatusCode::NO_CONTENT)
}

async fn upsert_crd_inner(
    state: &ServerState,
    kind: CrdKind,
    expected_name: Option<&str>,
    req: UpsertCrdRequest,
) -> Result<CrdEntryDto, ApiError> {
    let sys_ns = &state.config.kubernetes.system_namespace;

    match kind {
        CrdKind::Templates => {
            let mut obj: WorkspaceTemplate = parse_crd_payload(req)?;
            let name = validate_crd_name(&mut obj.metadata, expected_name)?;
            if let Some(existing) = state.store.get_template(&name).await? {
                if expected_name.is_none() {
                    return Err(ApiError::conflict(format!(
                        "WorkspaceTemplate '{name}' already exists"
                    )));
                }
                ensure_not_gitops(&existing.metadata)?;
            }
            ensure_not_gitops(&obj.metadata)?;
            validate_template_spec(&obj.spec)?;
            let saved = state.store.upsert_template(obj).await?;
            serialize_crd_dto("WorkspaceTemplate", &saved.metadata, &saved, sys_ns)
        }
        CrdKind::Quotas => {
            let mut obj: WorkspaceQuota = parse_crd_payload(req)?;
            let name = validate_crd_name(&mut obj.metadata, expected_name)?;
            if let Some(existing) = state.store.get_quota(&name).await? {
                if expected_name.is_none() {
                    return Err(ApiError::conflict(format!(
                        "WorkspaceQuota '{name}' already exists"
                    )));
                }
                ensure_not_gitops(&existing.metadata)?;
            }
            ensure_not_gitops(&obj.metadata)?;
            validate_quota_spec(&obj.spec)?;
            let saved = state.store.upsert_quota(obj).await?;
            serialize_crd_dto("WorkspaceQuota", &saved.metadata, &saved, sys_ns)
        }
        CrdKind::NetworkPolicies => {
            let mut obj: WorkspaceNetworkPolicy = parse_crd_payload(req)?;
            let name = validate_crd_name(&mut obj.metadata, expected_name)?;
            if let Some(existing) = state.store.get_network_policy(&name).await? {
                if expected_name.is_none() {
                    return Err(ApiError::conflict(format!(
                        "WorkspaceNetworkPolicy '{name}' already exists"
                    )));
                }
                ensure_not_gitops(&existing.metadata)?;
            }
            ensure_not_gitops(&obj.metadata)?;
            validate_network_policy_spec(&obj.spec)?;
            let saved = state.store.upsert_network_policy(obj).await?;
            serialize_crd_dto("WorkspaceNetworkPolicy", &saved.metadata, &saved, sys_ns)
        }
    }
}

fn parse_crd_payload<T: serde::de::DeserializeOwned>(req: UpsertCrdRequest) -> Result<T, ApiError> {
    if let Some(yaml) = req.yaml {
        serde_yaml_ng::from_str::<T>(&yaml)
            .map_err(|e| ApiError::bad_request(format!("Invalid CRD YAML: {e}")))
    } else if let Some(val) = req.object {
        serde_json::from_value::<T>(val)
            .map_err(|e| ApiError::bad_request(format!("Invalid CRD JSON: {e}")))
    } else {
        Err(ApiError::bad_request(
            "Request must provide either 'yaml' or 'object'".to_string(),
        ))
    }
}

fn validate_crd_name(meta: &mut ObjectMeta, expected: Option<&str>) -> Result<String, ApiError> {
    if let Some(exp) = expected {
        if let Some(actual) = meta.name.as_deref()
            && actual != exp
        {
            return Err(ApiError::bad_request(format!(
                "metadata.name '{actual}' does not match URL path '{exp}'"
            )));
        }
        meta.name = Some(exp.to_string());
    }

    let name = meta
        .name
        .clone()
        .filter(|s| !s.is_empty())
        .ok_or_else(|| ApiError::bad_request("metadata.name is required".to_string()))?;

    if !is_valid_dns_label(&name) {
        return Err(ApiError::bad_request(format!(
            "metadata.name '{name}' must be a valid DNS-1123 label"
        )));
    }
    Ok(name)
}

fn ensure_not_gitops(meta: &ObjectMeta) -> Result<(), ApiError> {
    if let Some(info) = detect_gitops_manager(meta) {
        let mgr = match info.manager {
            Some(keto_core::GitOpsManager::Flux) => "Flux",
            Some(keto_core::GitOpsManager::ArgoCd) => "ArgoCD",
            None => "GitOps",
        };
        return Err(ApiError::conflict(format!(
            "Resource is GitOps-managed by {mgr} and protected from UI edits ({})",
            info.reason.unwrap_or_default()
        )));
    }
    Ok(())
}

fn validate_template_spec(spec: &WorkspaceTemplateSpec) -> Result<(), ApiError> {
    if spec.display_name.trim().is_empty() {
        return Err(ApiError::bad_request(
            "spec.displayName must not be empty".to_string(),
        ));
    }
    if spec.container.image.trim().is_empty() {
        return Err(ApiError::bad_request(
            "spec.container.image must not be empty".to_string(),
        ));
    }
    let req_cpu = parse_cpu_millicores(&spec.resources.requests.cpu)
        .map_err(|e| ApiError::bad_request(format!("Invalid resources.requests.cpu: {e}")))?;
    let lim_cpu = parse_cpu_millicores(&spec.resources.limits.cpu)
        .map_err(|e| ApiError::bad_request(format!("Invalid resources.limits.cpu: {e}")))?;
    if req_cpu > lim_cpu {
        return Err(ApiError::bad_request(
            "resources.requests.cpu cannot exceed resources.limits.cpu".to_string(),
        ));
    }
    let req_mem = parse_bytes(&spec.resources.requests.memory)
        .map_err(|e| ApiError::bad_request(format!("Invalid resources.requests.memory: {e}")))?;
    let lim_mem = parse_bytes(&spec.resources.limits.memory)
        .map_err(|e| ApiError::bad_request(format!("Invalid resources.limits.memory: {e}")))?;
    if req_mem > lim_mem {
        return Err(ApiError::bad_request(
            "resources.requests.memory cannot exceed resources.limits.memory".to_string(),
        ));
    }
    parse_bytes(&spec.container.shm_size)
        .map_err(|e| ApiError::bad_request(format!("Invalid container.shmSize: {e}")))?;
    if spec.persistence.mode == PersistenceMode::Persistent {
        parse_bytes(&spec.persistence.size)
            .map_err(|e| ApiError::bad_request(format!("Invalid persistence.size: {e}")))?;
    }
    parse_duration(&spec.lifecycle.idle_timeout)
        .map_err(|e| ApiError::bad_request(format!("Invalid lifecycle.idleTimeout: {e}")))?;
    parse_duration(&spec.lifecycle.idle_warning_before)
        .map_err(|e| ApiError::bad_request(format!("Invalid lifecycle.idleWarningBefore: {e}")))?;
    parse_duration(&spec.lifecycle.startup_timeout)
        .map_err(|e| ApiError::bad_request(format!("Invalid lifecycle.startupTimeout: {e}")))?;
    parse_duration(&spec.lifecycle.max_duration)
        .map_err(|e| ApiError::bad_request(format!("Invalid lifecycle.maxDuration: {e}")))?;
    validate_extra_volumes(spec)
}

fn validate_extra_volumes(spec: &WorkspaceTemplateSpec) -> Result<(), ApiError> {
    let mut taken = vec![
        "/dev/shm",
        spec.persistence.mount_path.trim_end_matches('/'),
    ];
    for volume in &spec.volumes {
        let claim = volume.claim_name.as_str();
        if claim.is_empty() || sanitize_k8s_name(claim) != claim {
            return Err(ApiError::bad_request(format!(
                "Invalid volumes.claimName '{claim}'"
            )));
        }
        // Homes are named pvc-<user>-<template>: one user's files must not appear in everybody's workspace.
        if claim.starts_with("pvc-") {
            return Err(ApiError::bad_request(format!(
                "volumes.claimName '{claim}' is the home of a user"
            )));
        }
        let path = volume.mount_path.trim_end_matches('/');
        if !path.starts_with('/') || path.split('/').any(|part| part == "..") {
            return Err(ApiError::bad_request(format!(
                "volumes.mountPath '{}' must be an absolute path below /",
                volume.mount_path
            )));
        }
        if taken.contains(&path) {
            return Err(ApiError::bad_request(format!(
                "volumes.mountPath '{path}' is already in use"
            )));
        }
        taken.push(path);
    }
    Ok(())
}

fn validate_quota_spec(spec: &WorkspaceQuotaSpec) -> Result<(), ApiError> {
    if let Some(ref cpu) = spec.limits.max_total_cpu {
        parse_cpu_millicores(cpu)
            .map_err(|e| ApiError::bad_request(format!("Invalid limits.maxTotalCpu: {e}")))?;
    }
    if let Some(ref mem) = spec.limits.max_total_memory {
        parse_bytes(mem)
            .map_err(|e| ApiError::bad_request(format!("Invalid limits.maxTotalMemory: {e}")))?;
    }
    if let Some(ref storage) = spec.limits.max_total_storage {
        parse_bytes(storage)
            .map_err(|e| ApiError::bad_request(format!("Invalid limits.maxTotalStorage: {e}")))?;
    }
    Ok(())
}

fn validate_cidr(raw: &str) -> Result<(), ApiError> {
    let Some((addr_str, prefix_str)) = raw.split_once('/') else {
        return Err(ApiError::bad_request(format!(
            "Invalid CIDR '{raw}': missing '/prefix'"
        )));
    };
    let addr: IpAddr = addr_str
        .parse()
        .map_err(|_| ApiError::bad_request(format!("Invalid CIDR IP '{raw}'")))?;
    let prefix: u8 = prefix_str
        .parse()
        .map_err(|_| ApiError::bad_request(format!("Invalid CIDR prefix length '{raw}'")))?;
    let max_prefix = match addr {
        IpAddr::V4(_) => 32,
        IpAddr::V6(_) => 128,
    };
    if prefix > max_prefix {
        return Err(ApiError::bad_request(format!(
            "Invalid CIDR prefix length in '{raw}' (max {max_prefix})"
        )));
    }
    Ok(())
}

fn validate_network_policy_spec(spec: &WorkspaceNetworkPolicySpec) -> Result<(), ApiError> {
    for cidr in &spec.blocked_cidrs {
        validate_cidr(cidr)?;
    }
    for rule in &spec.allowed_egress {
        validate_cidr(&rule.cidr)?;
    }
    Ok(())
}

fn serialize_crd_dto<T: Serialize>(
    kind: &str,
    meta: &ObjectMeta,
    obj: &T,
    default_ns: &str,
) -> Result<CrdEntryDto, ApiError> {
    let gitops = detect_gitops_manager(meta).unwrap_or_else(GitOpsInfo::unmanaged);
    let raw_yaml = serde_yaml_ng::to_string(obj).map_err(ApiError::internal)?;
    let object = serde_json::to_value(obj).map_err(ApiError::internal)?;
    Ok(CrdEntryDto {
        kind: kind.to_string(),
        name: meta.name.clone().unwrap_or_default(),
        namespace: meta
            .namespace
            .clone()
            .unwrap_or_else(|| default_ns.to_string()),
        gitops,
        raw_yaml,
        object,
    })
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TemplateAccessTargetDto {
    pub name: String,
    pub display_name: String,
    pub category: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TemplateAccessResponse {
    pub policy: TemplateAccessPolicy,
    pub templates: Vec<TemplateAccessTargetDto>,
    pub rbac_groups: Vec<String>,
}

/// `GET /api/v1/admin/template-access` – Lists template access groups, per-user grants, and catalog targets.
pub async fn get_template_access(
    State(state): State<ServerState>,
    principal: Principal,
) -> Result<Json<TemplateAccessResponse>, ApiError> {
    require_any_perm(
        &principal,
        &["rbac.read", "rbac.manage", "templates.manage"],
    )?;
    let policy = state.template_access.get().await?;
    let mut templates = state.store.list_templates().await?;
    templates.sort_by(|a, b| {
        a.spec
            .sort_order
            .cmp(&b.spec.sort_order)
            .then_with(|| a.metadata.name.cmp(&b.metadata.name))
    });
    let templates = templates
        .into_iter()
        .filter_map(|t| {
            t.metadata.name.map(|name| TemplateAccessTargetDto {
                name,
                display_name: t.spec.display_name,
                category: t.spec.category,
            })
        })
        .collect();
    let rbac_groups = state
        .rbac
        .list_groups()
        .await
        .map_or_default(|gs| gs.into_iter().map(|g| g.name).collect());

    Ok(Json(TemplateAccessResponse {
        policy,
        templates,
        rbac_groups,
    }))
}

/// `PUT /api/v1/admin/template-access` – Replaces the default-deny app & desktop access policy.
pub async fn put_template_access(
    State(state): State<ServerState>,
    principal: Principal,
    Json(policy): Json<TemplateAccessPolicy>,
) -> Result<Json<TemplateAccessPolicy>, ApiError> {
    require_any_perm(&principal, &["rbac.manage", "templates.manage"])?;
    let saved = state.template_access.save(policy).await?;
    Ok(Json(saved))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extra_volumes_need_a_shared_claim_and_a_free_absolute_path() {
        let check = |volumes: serde_json::Value| {
            let spec = serde_json::from_value(serde_json::json!({
                "displayName": "Test",
                "container": { "image": "test" },
                "resources": {
                    "requests": { "cpu": "1", "memory": "1Gi" },
                    "limits": { "cpu": "1", "memory": "1Gi" },
                },
                "volumes": volumes,
            }))
            .unwrap();
            validate_template_spec(&spec).is_ok()
        };
        let one = |claim: &str, path: &str| {
            check(serde_json::json!([{ "claimName": claim, "mountPath": path }]))
        };
        assert!(check(serde_json::json!([])));
        assert!(one("games", "/games"));
        assert!(!one("pvc-alice-desktop", "/games"));
        assert!(!one("", "/games"));
        assert!(!one("../games", "/games"));
        for path in ["", "/", "games", "/config/", "/dev/shm", "/games/../etc"] {
            assert!(!one("games", path), "{path}");
        }
        assert!(!check(serde_json::json!([
            { "claimName": "a", "mountPath": "/games" },
            { "claimName": "b", "mountPath": "/games/" },
        ])));
    }
}
