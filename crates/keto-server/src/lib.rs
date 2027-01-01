pub mod capacity;
pub mod invite_store;
pub mod openapi;
pub mod preferences;
pub mod quota;
pub mod rbac_store;
pub mod routes;
pub mod selkies;
pub mod store;
pub mod template_access;
pub mod token_store;

pub use capacity::{
    ClusterCapacity, GpuSummary, NodeCapacity, TemplateAvailability, TemplateAvailabilityStatus,
    compute_cluster_capacity, compute_template_availability,
};
pub use invite_store::{GuestAwareResolver, InMemoryInviteStore, InviteStore, KubeInviteStore};
pub use preferences::{
    InMemoryPreferencesStore, KubePreferencesStore, Preferences, PreferencesStore,
};
pub use quota::{
    QuotaError, QuotaSummary, QuotaUsage, ResolvedQuota, check_launch_quota, evaluate_quota_usage,
    resolve_effective_quota,
};
pub use rbac_store::KubeRbacStore;
pub use routes::{ServerState, router};
pub use selkies::SelkiesTokenClient;
pub use store::{ControlPlaneStore, InMemoryControlPlaneStore, KubeControlPlaneStore, StoreError};
pub use template_access::{
    InMemoryTemplateAccessStore, KubeTemplateAccessStore, TemplateAccessGroup,
    TemplateAccessPolicy, TemplateAccessStore, UserTemplateAccess,
};
pub use token_store::{
    ApiTokenRecord, ApiTokenStore, InMemoryApiTokenStore, KetoTokenVerifier, KubeApiTokenStore,
    NewApiToken,
};

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use k8s_openapi::api::core::v1::{
        Container, Node, NodeCondition, NodeSpec, NodeStatus, Pod, PodSpec, PodStatus,
        ResourceRequirements,
    };
    use k8s_openapi::apimachinery::pkg::api::resource::Quantity;
    use k8s_openapi::apimachinery::pkg::apis::meta::v1::ObjectMeta;
    use keto_core::{
        AccessSpec, ContainerSpec, DesiredState, GpuSpec, LifecycleSpec, PersistenceMode,
        PersistenceSpec, QuotaLimits, QuotaScope, QuotaScopeType, ResourceQuantities, SelkiesSpec,
        Workspace, WorkspaceOwner, WorkspacePhase, WorkspaceQuota, WorkspaceQuotaSpec,
        WorkspaceResourcesSpec, WorkspaceSpec, WorkspaceStatus, WorkspaceTemplate,
        WorkspaceTemplateSpec,
    };
    use kronos_auth::Principal;

    use super::*;

    /// Forward-auth principal; the `admins` group maps to the `admin` role.
    fn principal(
        subject: impl Into<String>,
        username: impl Into<String>,
        groups: Vec<String>,
    ) -> Principal {
        let roles = BTreeMap::from([("admin".to_string(), vec!["admins".to_string()])]);
        Principal::new(
            subject,
            username,
            groups,
            kronos_auth::AuthMethod::ForwardAuth,
            &roles,
        )
    }

    fn test_principal(user: &str, groups: Vec<&str>) -> Principal {
        principal(
            format!("uid-{user}"),
            user.to_string(),
            groups.into_iter().map(ToString::to_string).collect(),
        )
    }

    fn test_template(
        name: &str,
        cpu: &str,
        mem: &str,
        gpu: Option<(&str, u32)>,
    ) -> WorkspaceTemplate {
        WorkspaceTemplate {
            metadata: ObjectMeta {
                name: Some(name.to_string()),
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
                selkies: SelkiesSpec::default(),
                persistence: PersistenceSpec {
                    mode: PersistenceMode::Persistent,
                    size: "20Gi".to_string(),
                    ..PersistenceSpec::default()
                },
                resources: WorkspaceResourcesSpec {
                    requests: ResourceQuantities {
                        cpu: "500m".to_string(),
                        memory: "1Gi".to_string(),
                    },
                    limits: ResourceQuantities {
                        cpu: cpu.to_string(),
                        memory: mem.to_string(),
                    },
                    gpu: gpu.map(|(r, c)| GpuSpec {
                        resource_name: r.to_string(),
                        count: c,
                    }),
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

    fn test_quota(
        name: &str,
        scope_type: QuotaScopeType,
        subject: Option<&str>,
        max_ws: u32,
    ) -> WorkspaceQuota {
        WorkspaceQuota {
            metadata: ObjectMeta {
                name: Some(name.to_string()),
                ..Default::default()
            },
            spec: WorkspaceQuotaSpec {
                scope: QuotaScope {
                    scope_type,
                    subject: subject.map(ToString::to_string),
                },
                limits: QuotaLimits {
                    max_concurrent_workspaces: Some(max_ws),
                    max_persistent_workspaces: Some(2),
                    max_total_cpu: Some("6".to_string()),
                    max_total_memory: Some("12Gi".to_string()),
                    max_total_gpu: Some(1),
                    max_total_storage: Some("40Gi".to_string()),
                },
            },
        }
    }

    #[test]
    fn quota_precedence_user_over_group_over_default_and_limits() {
        let quotas = vec![
            test_quota("default", QuotaScopeType::Default, None, 1),
            test_quota("users", QuotaScopeType::Group, Some("workspace-users"), 3),
            test_quota("power", QuotaScopeType::Group, Some("power-users"), 5),
            test_quota("alice-override", QuotaScopeType::User, Some("alice"), 10),
        ];

        // User override beats groups and default
        let alice = test_principal("alice", vec!["workspace-users", "power-users"]);
        let eff_alice = resolve_effective_quota(&alice, &quotas).unwrap();
        assert_eq!(eff_alice.scope_type, QuotaScopeType::User);
        assert_eq!(eff_alice.limits.max_concurrent_workspaces, Some(10));

        // Multiple groups resolve to highest matching group limit
        let bob = test_principal("bob", vec!["workspace-users", "power-users"]);
        let eff_bob = resolve_effective_quota(&bob, &quotas).unwrap();
        assert_eq!(eff_bob.scope_type, QuotaScopeType::Group);
        assert_eq!(eff_bob.limits.max_concurrent_workspaces, Some(5));

        // Unmatched groups fall back to Default
        let carol = test_principal("carol", vec!["guests"]);
        let eff_carol = resolve_effective_quota(&carol, &quotas).unwrap();
        assert_eq!(eff_carol.scope_type, QuotaScopeType::Default);
        assert_eq!(eff_carol.limits.max_concurrent_workspaces, Some(1));

        // Quota rejection when GPU or CPU limit exceeded
        let gpu_tpl = test_template("gpu-ws", "4", "8Gi", Some(("nvidia.com/gpu", 1)));
        let tpls = BTreeMap::from([("gpu-ws".to_string(), gpu_tpl.clone())]);
        let existing_ws = Workspace {
            metadata: ObjectMeta {
                name: Some("ws-bob-1".to_string()),
                ..Default::default()
            },
            spec: WorkspaceSpec {
                template_ref: "gpu-ws".to_string(),
                owner: WorkspaceOwner {
                    uid: bob.subject.clone(),
                    username: bob.username.clone(),
                },
                desired_state: DesiredState::Running,
                ephemeral: false,
                pvc_name: Some("pvc-1".to_string()),
                shares: vec![],
                extend_nonce: None,
                choice: None,
                guest: None,
            },
            status: Some(WorkspaceStatus {
                phase: WorkspacePhase::Ready,
                ..Default::default()
            }),
        };

        let usage = evaluate_quota_usage(&bob, &[existing_ws], &tpls);
        assert_eq!(usage.concurrent_workspaces, 1);
        assert_eq!(usage.total_gpu, 1);
        assert!(matches!(
            check_launch_quota(&gpu_tpl, true, &usage, Some(&eff_bob)),
            Err(QuotaError::Exceeded { .. })
        ));
    }

    #[test]
    fn gpu_cluster_capacity_computes_available_busy_and_node_offline() {
        let gpu_node = Node {
            metadata: ObjectMeta {
                name: Some("gpu-worker-01".to_string()),
                labels: Some(BTreeMap::from([(
                    "accelerator".into(),
                    "nvidia-gpu".into(),
                )])),
                ..Default::default()
            },
            spec: Some(NodeSpec::default()),
            status: Some(NodeStatus {
                allocatable: Some(BTreeMap::from([
                    ("cpu".into(), Quantity("8".into())),
                    ("memory".into(), Quantity("32Gi".into())),
                    ("nvidia.com/gpu".into(), Quantity("1".into())),
                ])),
                conditions: Some(vec![NodeCondition {
                    type_: "Ready".into(),
                    status: "True".into(),
                    ..Default::default()
                }]),
                ..Default::default()
            }),
        };

        let mut gpu_tpl = test_template("gpu-ws", "4", "8Gi", Some(("nvidia.com/gpu", 1)));
        gpu_tpl
            .spec
            .resources
            .node_selector
            .insert("accelerator".into(), "nvidia-gpu".into());

        // Free GPU slot -> Available (1/1)
        let cap_free = compute_cluster_capacity(std::slice::from_ref(&gpu_node), &[]);
        let avail = compute_template_availability(&gpu_tpl, &cap_free);
        assert_eq!(avail.status, TemplateAvailabilityStatus::Available);
        assert_eq!(avail.free_gpus, Some(1));
        assert_eq!(avail.total_gpus, Some(1));

        // Occupied GPU slot -> Busy (0/1)
        let gpu_pod = Pod {
            metadata: ObjectMeta {
                name: Some("ws-busy".into()),
                ..Default::default()
            },
            spec: Some(PodSpec {
                node_name: Some("gpu-worker-01".into()),
                containers: vec![Container {
                    name: "workspace".into(),
                    resources: Some(ResourceRequirements {
                        requests: Some(BTreeMap::from([
                            ("cpu".into(), Quantity("1".into())),
                            ("memory".into(), Quantity("2Gi".into())),
                            ("nvidia.com/gpu".into(), Quantity("1".into())),
                        ])),
                        ..Default::default()
                    }),
                    ..Default::default()
                }],
                ..Default::default()
            }),
            status: Some(PodStatus {
                phase: Some("Running".into()),
                ..Default::default()
            }),
        };

        let cap_busy = compute_cluster_capacity(std::slice::from_ref(&gpu_node), &[gpu_pod]);
        let busy = compute_template_availability(&gpu_tpl, &cap_busy);
        assert_eq!(busy.status, TemplateAvailabilityStatus::Busy);
        assert_eq!(busy.free_gpus, Some(0));

        // Node NotReady -> NodeOffline
        let mut offline_node = gpu_node;
        offline_node.status.as_mut().unwrap().conditions = Some(vec![NodeCondition {
            type_: "Ready".into(),
            status: "False".into(),
            ..Default::default()
        }]);
        let cap_offline = compute_cluster_capacity(&[offline_node], &[]);
        let offline = compute_template_availability(&gpu_tpl, &cap_offline);
        assert_eq!(offline.status, TemplateAvailabilityStatus::NodeOffline);
    }
}
