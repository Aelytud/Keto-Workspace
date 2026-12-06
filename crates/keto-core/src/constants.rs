use k8s_openapi::apimachinery::pkg::apis::meta::v1::ObjectMeta;
use serde::{Deserialize, Serialize};

/// Kubernetes API group for all Keto custom resources.
pub const KETO_GROUP: &str = "keto.io";

/// Kubernetes API version for all Keto custom resources.
pub const KETO_VERSION: &str = "v1alpha1";

/// Default namespace hosting Keto control-plane components and CRDs.
pub const DEFAULT_SYSTEM_NAMESPACE: &str = "keto-system";

/// Default isolated namespace hosting dynamically provisioned workspace workloads.
pub const DEFAULT_WORKSPACES_NAMESPACE: &str = "keto-workspaces";

/// Standard Kubernetes and Keto labels applied across managed resources.
pub const LABEL_OWNER: &str = "keto.io/owner";
pub const LABEL_OWNER_UID: &str = "keto.io/owner-uid";
pub const LABEL_TEMPLATE: &str = "keto.io/template";
pub const LABEL_WORKSPACE: &str = "keto.io/workspace";
pub const LABEL_WORKSPACE_NAMESPACE: &str = "keto.io/workspace-namespace";
pub const LABEL_MANAGED_BY: &str = "keto.io/managed-by";
pub const MANAGED_BY_OPERATOR: &str = "keto-operator";

pub const LABEL_K8S_NAME: &str = "app.kubernetes.io/name";
pub const LABEL_K8S_COMPONENT: &str = "app.kubernetes.io/component";
pub const LABEL_K8S_PART_OF: &str = "app.kubernetes.io/part-of";
pub const LABEL_K8S_NAMESPACE_NAME: &str = "kubernetes.io/metadata.name";

pub const COMPONENT_PROXY: &str = "proxy";
pub const COMPONENT_WORKSPACE: &str = "workspace";
pub const COMPONENT_PREPULL: &str = "prepull";

/// Finalizer ensuring ordered teardown of cross-namespace workspace resources.
pub const FINALIZER_WORKSPACE: &str = "keto.io/workspace-cleanup";

/// Annotation placed on a Workspace to trigger PVC reset during reconciliation.
pub const ANNOTATION_RESET_PVC: &str = "keto.io/reset-pvc";

/// Name of the prepull `DaemonSet` managed in the workspaces namespace.
pub const PREPULL_DAEMONSET_NAME: &str = "keto-image-prepuller";

/// `GitOps` controller managing a CRD.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum GitOpsManager {
    Flux,
    ArgoCd,
}

/// Metadata describing whether a CRD is reconciled by a `GitOps` tool.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GitOpsInfo {
    pub managed: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub manager: Option<GitOpsManager>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

impl GitOpsInfo {
    /// Returns a `GitOpsInfo` indicating the resource is not GitOps-managed.
    #[must_use]
    pub fn unmanaged() -> Self {
        Self {
            managed: false,
            manager: None,
            reason: None,
        }
    }
}

const FLUX_PREFIXES: &[&str] = &[
    "kustomize.toolkit.fluxcd.io/",
    "helm.toolkit.fluxcd.io/",
    "source.toolkit.fluxcd.io/",
];

const ARGOCD_PREFIXES: &[&str] = &["argocd.argoproj.io/"];

/// Detects whether Kubernetes object metadata indicates management by Flux or `ArgoCD`.
#[must_use]
pub fn detect_gitops_manager(meta: &ObjectMeta) -> Option<GitOpsInfo> {
    let keys = meta
        .annotations
        .iter()
        .flat_map(|m| m.keys())
        .chain(meta.labels.iter().flat_map(|m| m.keys()));

    for key in keys {
        if FLUX_PREFIXES.iter().any(|prefix| key.starts_with(prefix)) {
            return Some(GitOpsInfo {
                managed: true,
                manager: Some(GitOpsManager::Flux),
                reason: Some(format!("Detected Flux metadata key '{key}'")),
            });
        }
        if ARGOCD_PREFIXES.iter().any(|prefix| key.starts_with(prefix)) {
            return Some(GitOpsInfo {
                managed: true,
                manager: Some(GitOpsManager::ArgoCd),
                reason: Some(format!("Detected ArgoCD metadata key '{key}'")),
            });
        }
    }

    None
}
