pub mod access_group;
pub mod api_token;
pub mod config;
pub mod constants;
pub mod export;
pub mod guest;
pub mod network_policy;
pub mod quantity;
pub mod quota;
pub mod rbac;
pub mod template;
pub mod workspace;

pub use access_group::{AccessGroup, AccessGroupSpec};
pub use api_token::{ApiToken, ApiTokenSpec};
pub use config::{
    Config, KubernetesConfig, LeaderElectionConfig, OperatorConfig, ProxyConfig, ProxyRoutingMode,
    StreamRoutingMode, StreamsConfig, WebRtcConfig,
};
pub use constants::{
    ANNOTATION_RESET_PVC, COMPONENT_PREPULL, COMPONENT_PROXY, COMPONENT_WORKSPACE,
    DEFAULT_SYSTEM_NAMESPACE, DEFAULT_WORKSPACES_NAMESPACE, FINALIZER_WORKSPACE, GitOpsInfo,
    GitOpsManager, KETO_GROUP, KETO_VERSION, LABEL_K8S_COMPONENT, LABEL_K8S_NAME,
    LABEL_K8S_NAMESPACE_NAME, LABEL_K8S_PART_OF, LABEL_MANAGED_BY, LABEL_OWNER, LABEL_OWNER_UID,
    LABEL_TEMPLATE, LABEL_WORKSPACE, LABEL_WORKSPACE_NAMESPACE, MANAGED_BY_OPERATOR,
    PREPULL_DAEMONSET_NAME, detect_gitops_manager,
};
pub use export::{ExportError, all_crds, render_crd_files, render_crds_yaml};
pub use guest::{
    GUEST_SUFFIX, GuestInvite, GuestInviteSpec, GuestPass, guest_subject, invite_of, plain_name,
};
pub use network_policy::{
    CustomEgressRule, NetworkPolicyMode, PortSpec, WorkspaceNetworkPolicy,
    WorkspaceNetworkPolicySpec, default_blocked_cidrs,
};
pub use quantity::{
    DurationError, QuantityError, is_valid_dns_label, parse_bytes, parse_cpu_millicores,
    parse_duration, sanitize_k8s_name,
};
pub use quota::{QuotaLimits, QuotaScope, QuotaScopeType, WorkspaceQuota, WorkspaceQuotaSpec};
pub use rbac::{build_rbac_service, default_rbac_config};
pub use template::{
    AccessSpec, ContainerSecuritySpec, ContainerSpec, EnvVarSpec, GpuSpec, LifecycleSpec,
    PersistenceMode, PersistenceSpec, ResourceQuantities, SecurityPreset, SelkiesSpec,
    TolerationSpec, WorkspaceResourcesSpec, WorkspaceTemplate, WorkspaceTemplateSpec,
};
pub use workspace::{
    DesiredState, ShareGrant, ShareRole, Workspace, WorkspaceCondition, WorkspaceEvent,
    WorkspaceOwner, WorkspacePhase, WorkspaceSpec, WorkspaceStatus,
};

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use chrono::Duration;
    use k8s_openapi::apimachinery::pkg::apis::meta::v1::ObjectMeta;

    use super::*;

    #[test]
    fn parse_cpu_quantities() {
        assert_eq!(parse_cpu_millicores("500m").unwrap(), 500);
        assert_eq!(parse_cpu_millicores("4").unwrap(), 4000);
        assert_eq!(parse_cpu_millicores("1.5").unwrap(), 1500);
        assert_eq!(parse_cpu_millicores("0.25").unwrap(), 250);
        assert!(parse_cpu_millicores("").is_err());
        assert!(parse_cpu_millicores("-1").is_err());
        assert!(parse_cpu_millicores("1.5m").is_err());
    }

    #[test]
    fn parse_byte_quantities() {
        assert_eq!(parse_bytes("1024").unwrap(), 1024);
        assert_eq!(parse_bytes("1Ki").unwrap(), 1024);
        assert_eq!(parse_bytes("512Mi").unwrap(), 512 * 1024 * 1024);
        assert_eq!(parse_bytes("2Gi").unwrap(), 2 * 1024 * 1024 * 1024);
        assert_eq!(parse_bytes("1.5Gi").unwrap(), 1_610_612_736);
        assert_eq!(parse_bytes("20G").unwrap(), 20_000_000_000);
        assert_eq!(parse_bytes("1e3").unwrap(), 1000);
        assert_eq!(parse_bytes("1.5e3Mi").unwrap(), 1500 * 1024 * 1024);
        assert_eq!(parse_cpu_millicores("500e-3").unwrap(), 500);
        assert!(parse_bytes("").is_err());
        assert!(parse_bytes("-5Gi").is_err());
        assert!(parse_bytes("5Xi").is_err());
    }

    #[test]
    fn parse_human_durations() {
        assert_eq!(parse_duration("30m").unwrap(), Duration::minutes(30));
        assert_eq!(parse_duration("12h").unwrap(), Duration::hours(12));
        assert_eq!(parse_duration("1h30m").unwrap(), Duration::minutes(90));
        assert_eq!(parse_duration("90s").unwrap(), Duration::seconds(90));
        assert_eq!(parse_duration("2d").unwrap(), Duration::days(2));
        assert!(parse_duration("").is_err());
        assert!(parse_duration("0m").is_err());
        assert!(parse_duration("15w").is_err());
    }

    #[test]
    fn dns_label_sanitization_and_validation() {
        assert!(is_valid_dns_label("ws-alice-debian-desktop-a1b2"));
        assert!(!is_valid_dns_label("-leading"));
        assert!(!is_valid_dns_label("trailing-"));
        assert!(!is_valid_dns_label("UpperCase"));
        assert!(!is_valid_dns_label(&"a".repeat(64)));

        let sanitized = sanitize_k8s_name("Alice.Smith@Example.COM");
        assert_eq!(sanitized, "alice-smith-example-com");
        assert!(is_valid_dns_label(&sanitized));

        let long_sanitized = sanitize_k8s_name(&"Very_Long_User_Name_".repeat(6));
        assert!(long_sanitized.len() <= 63);
        assert!(is_valid_dns_label(&long_sanitized));
    }

    #[test]
    fn deserialize_architecture_examples() {
        let template_yaml = r#"
apiVersion: keto.io/v1alpha1
kind: WorkspaceTemplate
metadata:
  name: debian-desktop
  namespace: keto-system
spec:
  displayName: "Debian Desktop"
  description: "Full Linux workstation"
  category: "Desktop"
  icon: "mdi:desktop-classic"
  tags: ["linux", "debian"]
  sortOrder: 10
  container:
    image: "lscr.io/linuxserver/webtop:debian-xfce"
    imagePullPolicy: IfNotPresent
    shmSize: "1Gi"
    env:
      - name: PUID
        value: "1000"
  selkies:
    port: 3000
    tokenMode: false
    webrtcEnabled: false
    defaultCodec: "h264"
  persistence:
    mode: persistent
    storageClassName: "longhorn-fast"
    size: "20Gi"
    mountPath: "/config"
    allowUserReset: true
  resources:
    requests:
      cpu: "500m"
      memory: "1Gi"
    limits:
      cpu: "4"
      memory: "8Gi"
  prepull: true
  lifecycle:
    idleTimeout: "30m"
    idleWarningBefore: "5m"
    maxDuration: "12h"
    startupTimeout: "3m"
  access:
    allowedGroups: ["workspace-users", "admins"]
    allowedUsers: []
  networkPolicyRef: "internet-only"
"#;

        let tpl: WorkspaceTemplate = serde_yaml_ng::from_str(template_yaml).unwrap();
        assert_eq!(tpl.spec.display_name, "Debian Desktop");
        assert_eq!(tpl.spec.persistence.mode, PersistenceMode::Persistent);
        assert!(
            tpl.spec
                .allows_principal("u1", "alice", &["workspace-users".into()])
        );
        assert!(!tpl.spec.allows_principal("u2", "bob", &["guests".into()]));

        let ws_yaml = r#"
apiVersion: keto.io/v1alpha1
kind: Workspace
metadata:
  name: ws-alice-debian-desktop-a1b2
  namespace: keto-system
spec:
  templateRef: "debian-desktop"
  owner:
    uid: "8f3c2d10"
    username: "alice"
  desiredState: Running
  ephemeral: false
  pvcName: "pvc-alice-debian-desktop"
  shares:
    - id: "shr-9x8k2"
      role: Viewer
      createdBy: "alice"
      expiresAt: "2026-12-03T18:00:00Z"
status:
  phase: Ready
  activeConnections: 1
"#;
        let ws: Workspace = serde_yaml_ng::from_str(ws_yaml).unwrap();
        assert_eq!(ws.spec.desired_state, DesiredState::Running);
        assert_eq!(ws.status.as_ref().unwrap().phase, WorkspacePhase::Ready);
    }

    #[test]
    fn detect_flux_and_argocd() {
        let mut flux_labels = BTreeMap::new();
        flux_labels.insert("kustomize.toolkit.fluxcd.io/name".into(), "keto".into());
        let flux_meta = ObjectMeta {
            labels: Some(flux_labels),
            ..Default::default()
        };
        let info = detect_gitops_manager(&flux_meta).unwrap();
        assert!(info.managed);
        assert_eq!(info.manager, Some(GitOpsManager::Flux));

        let mut argo_anns = BTreeMap::new();
        argo_anns.insert("argocd.argoproj.io/tracking-id".into(), "keto:...".into());
        let argo_meta = ObjectMeta {
            annotations: Some(argo_anns),
            ..Default::default()
        };
        let info = detect_gitops_manager(&argo_meta).unwrap();
        assert!(info.managed);
        assert_eq!(info.manager, Some(GitOpsManager::ArgoCd));

        let plain = ObjectMeta::default();
        assert!(detect_gitops_manager(&plain).is_none());
    }

    #[test]
    fn render_all_crd_manifests() {
        let yaml = render_crds_yaml().unwrap();
        assert!(yaml.contains("workspacetemplates.keto.io"));
        assert!(yaml.contains("workspaces.keto.io"));
        assert!(yaml.contains("workspacequotas.keto.io"));
        assert!(yaml.contains("workspacenetworkpolicies.keto.io"));
        assert!(yaml.contains("accessgroups.keto.io"));
        assert!(yaml.contains("apitokens.keto.io"));
        assert!(yaml.contains("guestinvites.keto.io"));

        let files = render_crd_files().unwrap();
        assert_eq!(files.len(), 7);
        std::thread::sleep(std::time::Duration::from_millis(5));
        let files_second = render_crd_files().unwrap();
        assert_eq!(files, files_second);
    }

    #[test]
    fn network_policy_defaults_blocked_cidrs_when_omitted() {
        let np: WorkspaceNetworkPolicySpec = serde_json::from_str("{}").unwrap();
        assert_eq!(np.blocked_cidrs, default_blocked_cidrs());
    }

    #[test]
    fn validate_all_example_manifests() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .join("examples");

        for file in [
            "templates/debian-desktop.yaml",
            "templates/firefox-ephemeral.yaml",
            "templates/vscode-dev.yaml",
            "templates/gpu-desktop.yaml",
        ] {
            let raw = std::fs::read_to_string(root.join(file)).unwrap();
            let tpl: WorkspaceTemplate = serde_yaml_ng::from_str(&raw).unwrap();
            assert!(!tpl.spec.display_name.is_empty(), "{file}");
        }

        for file in ["quotas/default-quota.yaml", "quotas/power-users-quota.yaml"] {
            let raw = std::fs::read_to_string(root.join(file)).unwrap();
            let quota: WorkspaceQuota = serde_yaml_ng::from_str(&raw).unwrap();
            assert!(quota.metadata.name.is_some(), "{file}");
        }

        for file in [
            "network-policies/internet-only.yaml",
            "network-policies/homelab-lan.yaml",
            "network-policies/airgapped.yaml",
        ] {
            let raw = std::fs::read_to_string(root.join(file)).unwrap();
            let np: WorkspaceNetworkPolicy = serde_yaml_ng::from_str(&raw).unwrap();
            assert!(np.metadata.name.is_some(), "{file}");
        }

        for file in [
            "workspaces/sample-ephemeral.yaml",
            "workspaces/sample-persistent.yaml",
        ] {
            let raw = std::fs::read_to_string(root.join(file)).unwrap();
            let ws: Workspace = serde_yaml_ng::from_str(&raw).unwrap();
            assert!(!ws.spec.template_ref.is_empty(), "{file}");
        }
    }

    #[test]
    fn a_guest_is_known_by_subject_and_name() {
        assert_eq!(invite_of(&guest_subject("inv-1", "abc")), Some("inv-1"));
        assert_eq!(invite_of("uid-anna"), None);
        assert_eq!(invite_of("guest"), None);
        assert_eq!(plain_name("Anna (guest)"), "Anna");
        assert_eq!(plain_name("anna"), "anna");
    }
}
