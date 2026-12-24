use std::sync::Arc;

use kronos_rbac::{
    AccessLevel, PermissionCatalog, PermissionDef, RbacConfig, RbacService, RbacStore,
};

use crate::config::Config;

pub const PERM_WORKSPACES_READ: &str = "workspaces.read";
pub const PERM_WORKSPACES_LAUNCH: &str = "workspaces.launch";
pub const PERM_WORKSPACES_MANAGE: &str = "workspaces.manage";
pub const PERM_TEMPLATES_READ: &str = "templates.read";
pub const PERM_TEMPLATES_MANAGE: &str = "templates.manage";
pub const PERM_QUOTAS_READ: &str = "quotas.read";
pub const PERM_QUOTAS_MANAGE: &str = "quotas.manage";
pub const PERM_NETPOL_READ: &str = "network_policies.read";
pub const PERM_NETPOL_MANAGE: &str = "network_policies.manage";
pub const PERM_CAPACITY_READ: &str = "capacity.read";
pub const PERM_RBAC_READ: &str = "rbac.read";
pub const PERM_RBAC_MANAGE: &str = "rbac.manage";
pub const PERM_TOKENS_MANAGE: &str = "tokens.manage";

pub const PERMISSIONS: &[PermissionDef] = &[
    PermissionDef {
        key: PERM_WORKSPACES_READ,
        domain: "Workspaces",
        label: "View own workspaces",
        description: "Inspect active and stopped Selkies workspace sessions owned by or shared with you.",
        access: AccessLevel::Read,
    },
    PermissionDef {
        key: PERM_WORKSPACES_LAUNCH,
        domain: "Workspaces",
        label: "Launch & control workspaces",
        description: "Launch, stop, extend, reset storage, and share workspace sessions.",
        access: AccessLevel::Write,
    },
    PermissionDef {
        key: PERM_WORKSPACES_MANAGE,
        domain: "Workspaces",
        label: "Manage all workspaces",
        description: "Inspect and force-stop workspace sessions belonging to any user.",
        access: AccessLevel::Manage,
    },
    PermissionDef {
        key: PERM_TEMPLATES_READ,
        domain: "Catalog & policies",
        label: "Browse workspace catalog",
        description: "View workspace templates and live GPU/cluster availability.",
        access: AccessLevel::Read,
    },
    PermissionDef {
        key: PERM_TEMPLATES_MANAGE,
        domain: "Catalog & policies",
        label: "Manage templates",
        description: "Create, edit, and delete WorkspaceTemplate CRDs regardless of allowedGroups.",
        access: AccessLevel::Manage,
    },
    PermissionDef {
        key: PERM_QUOTAS_READ,
        domain: "Catalog & policies",
        label: "View workspace quotas",
        description: "Inspect cluster WorkspaceQuota CRDs.",
        access: AccessLevel::Read,
    },
    PermissionDef {
        key: PERM_QUOTAS_MANAGE,
        domain: "Catalog & policies",
        label: "Manage workspace quotas",
        description: "Create, edit, and delete WorkspaceQuota CRDs.",
        access: AccessLevel::Manage,
    },
    PermissionDef {
        key: PERM_NETPOL_READ,
        domain: "Catalog & policies",
        label: "View network policies",
        description: "Inspect WorkspaceNetworkPolicy CRDs.",
        access: AccessLevel::Read,
    },
    PermissionDef {
        key: PERM_NETPOL_MANAGE,
        domain: "Catalog & policies",
        label: "Manage network policies",
        description: "Create, edit, and delete WorkspaceNetworkPolicy CRDs.",
        access: AccessLevel::Manage,
    },
    PermissionDef {
        key: PERM_CAPACITY_READ,
        domain: "Cluster",
        label: "View cluster capacity",
        description: "Inspect CPU, memory, and GPU node utilization across worker nodes.",
        access: AccessLevel::Read,
    },
    PermissionDef {
        key: PERM_RBAC_READ,
        domain: "Access",
        label: "View access groups",
        description: "Inspect Authentik group mappings and their permission matrix.",
        access: AccessLevel::Read,
    },
    PermissionDef {
        key: PERM_RBAC_MANAGE,
        domain: "Access",
        label: "Manage access groups",
        description: "Create, edit, and delete Authentik AccessGroup CRDs.",
        access: AccessLevel::Manage,
    },
    PermissionDef {
        key: PERM_TOKENS_MANAGE,
        domain: "Access",
        label: "Manage personal API tokens",
        description: "Create, list, and revoke personal Bearer API tokens for programmatic access.",
        access: AccessLevel::Write,
    },
];

pub const DEFAULT_ACCESS_PERMISSIONS: &[&str] = &[
    PERM_WORKSPACES_READ,
    PERM_WORKSPACES_LAUNCH,
    PERM_TEMPLATES_READ,
    PERM_TOKENS_MANAGE,
];

pub fn catalog() -> PermissionCatalog {
    PermissionCatalog::new(PERMISSIONS)
}

pub fn default_rbac_config() -> RbacConfig {
    RbacConfig::for_app("keto")
}

pub fn build_rbac_service(store: Arc<dyn RbacStore>, cfg: &Config) -> RbacService {
    let mut bootstrap_admins = Vec::new();
    if let Some(groups) = cfg.auth.roles.get("admin") {
        bootstrap_admins.extend(groups.iter().cloned());
    }
    RbacService::new(
        store,
        catalog(),
        cfg.rbac.clone(),
        DEFAULT_ACCESS_PERMISSIONS.iter().copied(),
        bootstrap_admins,
    )
    .with_directory(kronos_rbac::Directory::new(
        &cfg.rbac.directory,
        &cfg.auth.oidc,
    ))
}
