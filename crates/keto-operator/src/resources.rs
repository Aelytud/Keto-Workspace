use std::collections::{BTreeMap, BTreeSet};

use k8s_openapi::api::apps::v1::{DaemonSet, DaemonSetSpec};
use k8s_openapi::api::core::v1::{
    Capabilities, Container, EmptyDirVolumeSource, EnvVar, EnvVarSource, PersistentVolumeClaim,
    PersistentVolumeClaimSpec, Pod, PodSecurityContext, PodSpec, Probe, ResourceRequirements,
    Secret, SecretKeySelector, SecurityContext, Service, ServicePort, ServiceSpec, TCPSocketAction,
    Toleration, Volume, VolumeMount, VolumeResourceRequirements,
};
use k8s_openapi::api::networking::v1::{
    IPBlock, NetworkPolicy, NetworkPolicyEgressRule, NetworkPolicyIngressRule, NetworkPolicyPeer,
    NetworkPolicyPort, NetworkPolicySpec,
};
use k8s_openapi::apimachinery::pkg::api::resource::Quantity;
use k8s_openapi::apimachinery::pkg::apis::meta::v1::{LabelSelector, ObjectMeta};
use k8s_openapi::apimachinery::pkg::util::intstr::IntOrString;
use keto_core::{
    COMPONENT_PREPULL, COMPONENT_PROXY, COMPONENT_WORKSPACE, LABEL_K8S_COMPONENT, LABEL_K8S_NAME,
    LABEL_K8S_NAMESPACE_NAME, LABEL_K8S_PART_OF, LABEL_MANAGED_BY, LABEL_OWNER, LABEL_OWNER_UID,
    LABEL_TEMPLATE, LABEL_WORKSPACE, LABEL_WORKSPACE_NAMESPACE, MANAGED_BY_OPERATOR,
    NetworkPolicyMode, PREPULL_DAEMONSET_NAME, PersistenceMode, Workspace,
    WorkspaceNetworkPolicySpec, WorkspaceTemplate, sanitize_k8s_name,
};
use rand::Rng;

use keto_core::WebRtcConfig;

const DISALLOWED_CAPABILITIES: &[&str] = &[
    "ALL",
    "SYS_ADMIN",
    "NET_ADMIN",
    "SYS_MODULE",
    "SYS_PTRACE",
    "SYS_RAWIO",
    "DAC_READ_SEARCH",
];

/// Generates a cryptographically random 32-byte hex-encoded per-session secret.
#[must_use]
pub fn generate_session_secret() -> String {
    let mut bytes = [0u8; 32];
    rand::rng().fill_bytes(&mut bytes);
    let mut out = String::with_capacity(64);
    for b in bytes {
        use std::fmt::Write;
        let _ = write!(out, "{b:02x}");
    }
    out
}

/// Computes the standard Kubernetes labels attached to every resource belonging to `ws`.
#[must_use]
pub fn workspace_labels(ws: &Workspace, system_namespace: &str) -> BTreeMap<String, String> {
    let ws_name = ws.metadata.name.as_deref().unwrap_or("workspace");
    BTreeMap::from([
        (LABEL_WORKSPACE.to_string(), ws_name.to_string()),
        (
            LABEL_WORKSPACE_NAMESPACE.to_string(),
            system_namespace.to_string(),
        ),
        (
            LABEL_OWNER.to_string(),
            sanitize_k8s_name(&ws.spec.owner.username),
        ),
        (
            LABEL_OWNER_UID.to_string(),
            sanitize_k8s_name(&ws.spec.owner.uid),
        ),
        (
            LABEL_TEMPLATE.to_string(),
            sanitize_k8s_name(&ws.spec.template_ref),
        ),
        (
            LABEL_MANAGED_BY.to_string(),
            MANAGED_BY_OPERATOR.to_string(),
        ),
        (LABEL_K8S_PART_OF.to_string(), "keto".to_string()),
        (
            LABEL_K8S_COMPONENT.to_string(),
            COMPONENT_WORKSPACE.to_string(),
        ),
    ])
}

/// Computes the deterministic PVC name for a persistent workspace.
#[must_use]
pub fn pvc_name_for(ws: &Workspace) -> String {
    if let Some(explicit) = ws.spec.pvc_name.as_deref().filter(|s| !s.is_empty()) {
        return sanitize_k8s_name(explicit);
    }
    sanitize_k8s_name(&format!(
        "pvc-{}-{}",
        ws.spec.owner.username, ws.spec.template_ref
    ))
}

/// Computes the deterministic per-session Secret name for a workspace.
#[must_use]
pub fn secret_name_for(ws_name: &str) -> String {
    sanitize_k8s_name(&format!("{ws_name}-session"))
}

/// Builds a persistent volume claim in `workspaces_namespace` (without Pod `ownerReferences`).
#[must_use]
pub fn build_pvc(
    ws: &Workspace,
    tpl: &WorkspaceTemplate,
    system_namespace: &str,
    workspaces_namespace: &str,
) -> PersistentVolumeClaim {
    let name = pvc_name_for(ws);
    let mut labels = BTreeMap::from([
        (
            LABEL_OWNER.to_string(),
            sanitize_k8s_name(&ws.spec.owner.username),
        ),
        (
            LABEL_OWNER_UID.to_string(),
            sanitize_k8s_name(&ws.spec.owner.uid),
        ),
        (
            LABEL_TEMPLATE.to_string(),
            sanitize_k8s_name(&ws.spec.template_ref),
        ),
        (
            LABEL_WORKSPACE_NAMESPACE.to_string(),
            system_namespace.to_string(),
        ),
        (
            LABEL_MANAGED_BY.to_string(),
            MANAGED_BY_OPERATOR.to_string(),
        ),
        (LABEL_K8S_PART_OF.to_string(), "keto".to_string()),
    ]);
    if let Some(ws_name) = ws.metadata.name.as_deref() {
        labels.insert(LABEL_WORKSPACE.to_string(), ws_name.to_string());
    }

    PersistentVolumeClaim {
        metadata: ObjectMeta {
            name: Some(name),
            namespace: Some(workspaces_namespace.to_string()),
            labels: Some(labels),
            ..Default::default()
        },
        spec: Some(PersistentVolumeClaimSpec {
            access_modes: Some(vec!["ReadWriteOnce".to_string()]),
            storage_class_name: tpl.spec.persistence.storage_class_name.clone(),
            resources: Some(VolumeResourceRequirements {
                requests: Some(BTreeMap::from([(
                    "storage".to_string(),
                    Quantity(tpl.spec.persistence.size.clone()),
                )])),
                ..Default::default()
            }),
            ..Default::default()
        }),
        ..Default::default()
    }
}

/// Builds the per-session Secret holding either `SELKIES_MASTER_TOKEN` or Basic Auth credentials,
/// plus optional TURN relay credentials when WebRTC is enabled.
#[must_use]
pub fn build_session_secret(
    ws: &Workspace,
    tpl: &WorkspaceTemplate,
    secret_token: &str,
    system_namespace: &str,
    workspaces_namespace: &str,
    webrtc: &WebRtcConfig,
) -> Secret {
    let ws_name = ws.metadata.name.as_deref().unwrap_or("workspace");
    let secret_name = secret_name_for(ws_name);
    let mut data = BTreeMap::new();

    if tpl.spec.selkies.token_mode {
        data.insert("SELKIES_MASTER_TOKEN".to_string(), secret_token.to_string());
    } else {
        data.insert("CUSTOM_USER".to_string(), "keto".to_string());
        data.insert("PASSWORD".to_string(), secret_token.to_string());
    }

    if tpl.spec.selkies.webrtc_enabled && webrtc.enabled {
        if let Some(secret) = webrtc
            .turn_shared_secret
            .as_deref()
            .filter(|s| !s.is_empty())
        {
            data.insert("SELKIES_TURN_SHARED_SECRET".to_string(), secret.to_string());
        }
        if let Some(user) = webrtc.turn_username.as_deref().filter(|s| !s.is_empty()) {
            data.insert("SELKIES_TURN_USERNAME".to_string(), user.to_string());
        }
    }

    Secret {
        metadata: ObjectMeta {
            name: Some(secret_name),
            namespace: Some(workspaces_namespace.to_string()),
            labels: Some(workspace_labels(ws, system_namespace)),
            ..Default::default()
        },
        type_: Some("Opaque".to_string()),
        string_data: Some(data),
        ..Default::default()
    }
}

/// Builds the hardened workspace Pod in `workspaces_namespace`.
#[must_use]
pub fn build_pod(
    ws: &Workspace,
    tpl: &WorkspaceTemplate,
    secret_name: &str,
    system_namespace: &str,
    workspaces_namespace: &str,
    webrtc: &WebRtcConfig,
) -> Pod {
    let ws_name = ws
        .metadata
        .name
        .as_deref()
        .unwrap_or("workspace")
        .to_string();
    let labels = workspace_labels(ws, system_namespace);

    let mut env: Vec<EnvVar> = tpl
        .spec
        .container
        .env
        .iter()
        .map(|e| EnvVar {
            name: e.name.clone(),
            value: Some(e.value.clone()),
            value_from: None,
        })
        .collect();

    if tpl.spec.selkies.token_mode {
        env.push(secret_env_var(
            "SELKIES_MASTER_TOKEN",
            secret_name,
            "SELKIES_MASTER_TOKEN",
        ));
    } else {
        env.push(secret_env_var("CUSTOM_USER", secret_name, "CUSTOM_USER"));
        env.push(secret_env_var("PASSWORD", secret_name, "PASSWORD"));
    }

    env.push(EnvVar {
        name: "SELKIES_ENABLE_WEBRTC".to_string(),
        value: Some((tpl.spec.selkies.webrtc_enabled && webrtc.enabled).to_string()),
        value_from: None,
    });
    if tpl.spec.selkies.webrtc_enabled && webrtc.enabled {
        if let Some(host) = webrtc.turn_server.as_deref().filter(|s| !s.is_empty()) {
            env.push(EnvVar {
                name: "SELKIES_TURN_HOST".to_string(),
                value: Some(host.to_string()),
                value_from: None,
            });
            env.push(EnvVar {
                name: "SELKIES_TURN_PORT".to_string(),
                value: Some(webrtc.turn_port.to_string()),
                value_from: None,
            });
            env.push(EnvVar {
                name: "SELKIES_TURN_PROTOCOL".to_string(),
                value: Some(webrtc.turn_protocol.clone()),
                value_from: None,
            });
        }
        if webrtc
            .turn_shared_secret
            .as_deref()
            .is_some_and(|s| !s.is_empty())
        {
            env.push(secret_env_var(
                "SELKIES_TURN_SHARED_SECRET",
                secret_name,
                "SELKIES_TURN_SHARED_SECRET",
            ));
        }
        if webrtc
            .turn_username
            .as_deref()
            .is_some_and(|s| !s.is_empty())
        {
            env.push(secret_env_var(
                "SELKIES_TURN_USERNAME",
                secret_name,
                "SELKIES_TURN_USERNAME",
            ));
        }
    }
    env.push(EnvVar {
        name: "SELKIES_ENCODER".to_string(),
        value: Some(tpl.spec.selkies.default_codec.clone()),
        value_from: None,
    });

    let mut requests = BTreeMap::from([
        (
            "cpu".to_string(),
            Quantity(tpl.spec.resources.requests.cpu.clone()),
        ),
        (
            "memory".to_string(),
            Quantity(tpl.spec.resources.requests.memory.clone()),
        ),
    ]);
    let mut limits = BTreeMap::from([
        (
            "cpu".to_string(),
            Quantity(tpl.spec.resources.limits.cpu.clone()),
        ),
        (
            "memory".to_string(),
            Quantity(tpl.spec.resources.limits.memory.clone()),
        ),
    ]);

    if let Some(ref gpu) = tpl.spec.resources.gpu
        && gpu.count > 0
    {
        let qty = Quantity(gpu.count.to_string());
        requests.insert(gpu.resource_name.clone(), qty.clone());
        limits.insert(gpu.resource_name.clone(), qty);
    }

    let safe_add_caps: Vec<String> = tpl
        .spec
        .container
        .security
        .add_capabilities
        .iter()
        .map(|c| c.trim().to_ascii_uppercase())
        .filter(|c| !c.is_empty() && !DISALLOWED_CAPABILITIES.contains(&c.as_str()))
        .collect();

    let security_context = SecurityContext {
        privileged: Some(false),
        allow_privilege_escalation: Some(tpl.spec.container.security.allow_privilege_escalation),
        run_as_non_root: tpl.spec.container.security.run_as_non_root,
        run_as_user: tpl.spec.container.security.run_as_user,
        run_as_group: tpl.spec.container.security.run_as_group,
        capabilities: Some(Capabilities {
            drop: Some(vec!["ALL".to_string()]),
            add: if safe_add_caps.is_empty() {
                None
            } else {
                Some(safe_add_caps)
            },
        }),
        ..Default::default()
    };

    let use_pvc = !ws.spec.ephemeral && tpl.spec.persistence.mode == PersistenceMode::Persistent;
    let data_volume = if use_pvc {
        Volume {
            name: "workspace-data".to_string(),
            persistent_volume_claim: Some(
                k8s_openapi::api::core::v1::PersistentVolumeClaimVolumeSource {
                    claim_name: pvc_name_for(ws),
                    read_only: Some(false),
                },
            ),
            ..Default::default()
        }
    } else {
        Volume {
            name: "workspace-data".to_string(),
            empty_dir: Some(EmptyDirVolumeSource::default()),
            ..Default::default()
        }
    };

    let shm_volume = Volume {
        name: "dshm".to_string(),
        empty_dir: Some(EmptyDirVolumeSource {
            medium: Some("Memory".to_string()),
            size_limit: Some(Quantity(tpl.spec.container.shm_size.clone())),
            ..Default::default()
        }),
        ..Default::default()
    };

    let volume_mounts = vec![
        VolumeMount {
            name: "dshm".to_string(),
            mount_path: "/dev/shm".to_string(),
            ..Default::default()
        },
        VolumeMount {
            name: "workspace-data".to_string(),
            mount_path: tpl.spec.persistence.mount_path.clone(),
            ..Default::default()
        },
    ];

    let selkies_port = i32::from(tpl.spec.selkies.port);
    let readiness_probe = Probe {
        tcp_socket: Some(TCPSocketAction {
            port: IntOrString::Int(selkies_port),
            host: None,
        }),
        initial_delay_seconds: Some(2),
        period_seconds: Some(3),
        timeout_seconds: Some(2),
        failure_threshold: Some(30),
        ..Default::default()
    };

    let container = Container {
        name: "workspace".to_string(),
        image: Some(tpl.spec.container.image.clone()),
        image_pull_policy: Some(tpl.spec.container.image_pull_policy.clone()),
        command: if tpl.spec.container.command.is_empty() {
            None
        } else {
            Some(tpl.spec.container.command.clone())
        },
        args: if tpl.spec.container.args.is_empty() {
            None
        } else {
            Some(tpl.spec.container.args.clone())
        },
        env: Some(env),
        ports: Some(vec![k8s_openapi::api::core::v1::ContainerPort {
            name: Some("selkies".to_string()),
            container_port: selkies_port,
            protocol: Some("TCP".to_string()),
            ..Default::default()
        }]),
        resources: Some(ResourceRequirements {
            requests: Some(requests),
            limits: Some(limits),
            ..Default::default()
        }),
        security_context: Some(security_context),
        volume_mounts: Some(volume_mounts),
        readiness_probe: Some(readiness_probe),
        ..Default::default()
    };

    let tolerations = if tpl.spec.resources.tolerations.is_empty() {
        None
    } else {
        Some(
            tpl.spec
                .resources
                .tolerations
                .iter()
                .map(|t| Toleration {
                    key: t.key.clone(),
                    operator: t.operator.clone(),
                    value: t.value.clone(),
                    effect: t.effect.clone(),
                    toleration_seconds: t.toleration_seconds,
                })
                .collect(),
        )
    };

    let node_selector = if tpl.spec.resources.node_selector.is_empty() {
        None
    } else {
        Some(tpl.spec.resources.node_selector.clone())
    };

    Pod {
        metadata: ObjectMeta {
            name: Some(ws_name),
            namespace: Some(workspaces_namespace.to_string()),
            labels: Some(labels),
            ..Default::default()
        },
        spec: Some(PodSpec {
            automount_service_account_token: Some(false),
            enable_service_links: Some(false),
            restart_policy: Some("Never".to_string()),
            security_context: Some(PodSecurityContext {
                seccomp_profile: Some(k8s_openapi::api::core::v1::SeccompProfile {
                    type_: "RuntimeDefault".to_string(),
                    localhost_profile: None,
                }),
                ..Default::default()
            }),
            containers: vec![container],
            volumes: Some(vec![shm_volume, data_volume]),
            node_selector,
            tolerations,
            ..Default::default()
        }),
        ..Default::default()
    }
}

fn secret_env_var(env_name: &str, secret_name: &str, key: &str) -> EnvVar {
    EnvVar {
        name: env_name.to_string(),
        value: None,
        value_from: Some(EnvVarSource {
            secret_key_ref: Some(SecretKeySelector {
                name: secret_name.to_string(),
                key: key.to_string(),
                optional: Some(false),
            }),
            ..Default::default()
        }),
    }
}

/// Builds the `ClusterIP` Service exposing port `selkies.port` for `keto-proxy`.
#[must_use]
pub fn build_service(
    ws: &Workspace,
    tpl: &WorkspaceTemplate,
    system_namespace: &str,
    workspaces_namespace: &str,
) -> Service {
    let ws_name = ws
        .metadata
        .name
        .as_deref()
        .unwrap_or("workspace")
        .to_string();
    let selkies_port = i32::from(tpl.spec.selkies.port);

    Service {
        metadata: ObjectMeta {
            name: Some(ws_name.clone()),
            namespace: Some(workspaces_namespace.to_string()),
            labels: Some(workspace_labels(ws, system_namespace)),
            ..Default::default()
        },
        spec: Some(ServiceSpec {
            type_: Some("ClusterIP".to_string()),
            selector: Some(BTreeMap::from([(LABEL_WORKSPACE.to_string(), ws_name)])),
            ports: Some(vec![ServicePort {
                name: Some("selkies".to_string()),
                port: selkies_port,
                target_port: Some(IntOrString::Int(selkies_port)),
                protocol: Some("TCP".to_string()),
                ..Default::default()
            }]),
            ..Default::default()
        }),
        ..Default::default()
    }
}

/// Builds the per-workspace Kubernetes `NetworkPolicy` enforcing Layer 3 isolation.
///
/// Ingress is unconditionally restricted exclusively to `keto-proxy` Pods in `system_namespace`.
#[must_use]
pub fn build_network_policy(
    ws: &Workspace,
    tpl: &WorkspaceTemplate,
    policy: &WorkspaceNetworkPolicySpec,
    system_namespace: &str,
    workspaces_namespace: &str,
) -> NetworkPolicy {
    let ws_name = ws
        .metadata
        .name
        .as_deref()
        .unwrap_or("workspace")
        .to_string();
    let selkies_port = i32::from(tpl.spec.selkies.port);

    let ingress_rule = NetworkPolicyIngressRule {
        from: Some(vec![NetworkPolicyPeer {
            namespace_selector: Some(LabelSelector {
                match_labels: Some(BTreeMap::from([(
                    LABEL_K8S_NAMESPACE_NAME.to_string(),
                    system_namespace.to_string(),
                )])),
                ..Default::default()
            }),
            pod_selector: Some(LabelSelector {
                match_labels: Some(BTreeMap::from([(
                    LABEL_K8S_COMPONENT.to_string(),
                    COMPONENT_PROXY.to_string(),
                )])),
                ..Default::default()
            }),
            ..Default::default()
        }]),
        ports: Some(vec![NetworkPolicyPort {
            protocol: Some("TCP".to_string()),
            port: Some(IntOrString::Int(selkies_port)),
            ..Default::default()
        }]),
    };

    let mut egress_rules = Vec::new();
    match policy.mode {
        NetworkPolicyMode::Airgapped => {
            // Airgapped blocks all egress, including DNS.
        }
        NetworkPolicyMode::InternetOnly => {
            if policy.allow_dns {
                egress_rules.push(dns_egress_rule());
            }
            egress_rules.extend(internet_egress_rules(&policy.blocked_cidrs));
        }
        NetworkPolicyMode::CustomEgress => {
            if policy.allow_dns {
                egress_rules.push(dns_egress_rule());
            }
            for rule in &policy.allowed_egress {
                let ports = if rule.ports.is_empty() {
                    None
                } else {
                    Some(
                        rule.ports
                            .iter()
                            .map(|p| NetworkPolicyPort {
                                protocol: Some(p.protocol.to_ascii_uppercase()),
                                port: Some(IntOrString::Int(i32::from(p.port))),
                                ..Default::default()
                            })
                            .collect(),
                    )
                };
                egress_rules.push(NetworkPolicyEgressRule {
                    to: Some(vec![NetworkPolicyPeer {
                        ip_block: Some(IPBlock {
                            cidr: rule.cidr.clone(),
                            except: None,
                        }),
                        ..Default::default()
                    }]),
                    ports,
                });
            }
            if policy.allow_internet_in_custom_mode {
                egress_rules.extend(internet_egress_rules(&policy.blocked_cidrs));
            }
        }
    }

    NetworkPolicy {
        metadata: ObjectMeta {
            name: Some(ws_name.clone()),
            namespace: Some(workspaces_namespace.to_string()),
            labels: Some(workspace_labels(ws, system_namespace)),
            ..Default::default()
        },
        spec: Some(NetworkPolicySpec {
            pod_selector: Some(LabelSelector {
                match_labels: Some(BTreeMap::from([(LABEL_WORKSPACE.to_string(), ws_name)])),
                ..Default::default()
            }),
            policy_types: Some(vec!["Ingress".to_string(), "Egress".to_string()]),
            ingress: Some(vec![ingress_rule]),
            egress: Some(egress_rules),
        }),
    }
}

fn dns_egress_rule() -> NetworkPolicyEgressRule {
    NetworkPolicyEgressRule {
        to: Some(vec![NetworkPolicyPeer {
            namespace_selector: Some(LabelSelector {
                match_labels: Some(BTreeMap::from([(
                    LABEL_K8S_NAMESPACE_NAME.to_string(),
                    "kube-system".to_string(),
                )])),
                ..Default::default()
            }),
            ..Default::default()
        }]),
        ports: Some(vec![
            NetworkPolicyPort {
                protocol: Some("UDP".to_string()),
                port: Some(IntOrString::Int(53)),
                ..Default::default()
            },
            NetworkPolicyPort {
                protocol: Some("TCP".to_string()),
                port: Some(IntOrString::Int(53)),
                ..Default::default()
            },
        ]),
    }
}

fn internet_egress_rules(blocked_cidrs: &[String]) -> Vec<NetworkPolicyEgressRule> {
    let mut v4_except = Vec::new();
    let mut v6_except = Vec::new();
    for cidr in blocked_cidrs {
        if cidr.contains(':') {
            v6_except.push(cidr.clone());
        } else {
            v4_except.push(cidr.clone());
        }
    }

    vec![
        NetworkPolicyEgressRule {
            to: Some(vec![NetworkPolicyPeer {
                ip_block: Some(IPBlock {
                    cidr: "0.0.0.0/0".to_string(),
                    except: if v4_except.is_empty() {
                        None
                    } else {
                        Some(v4_except)
                    },
                }),
                ..Default::default()
            }]),
            ports: None,
        },
        NetworkPolicyEgressRule {
            to: Some(vec![NetworkPolicyPeer {
                ip_block: Some(IPBlock {
                    cidr: "::/0".to_string(),
                    except: if v6_except.is_empty() {
                        None
                    } else {
                        Some(v6_except)
                    },
                }),
                ..Default::default()
            }]),
            ports: None,
        },
    ]
}

/// Builds the node image prepuller `DaemonSet` for templates with `prepull: true`.
#[must_use]
pub fn build_prepull_daemonset(
    templates: &[WorkspaceTemplate],
    workspaces_namespace: &str,
    pause_image: &str,
) -> Option<DaemonSet> {
    let mut unique_images: BTreeSet<(String, String)> = BTreeSet::new();
    for tpl in templates {
        if tpl.spec.prepull && !tpl.spec.container.image.trim().is_empty() {
            unique_images.insert((
                tpl.spec.container.image.clone(),
                tpl.spec.container.image_pull_policy.clone(),
            ));
        }
    }

    if unique_images.is_empty() {
        return None;
    }

    let init_containers: Vec<Container> = unique_images
        .into_iter()
        .enumerate()
        .map(|(idx, (image, pull_policy))| Container {
            name: format!("prepull-{idx}"),
            image: Some(image),
            image_pull_policy: Some(pull_policy),
            command: Some(vec![
                "/bin/sh".to_string(),
                "-c".to_string(),
                "exit 0".to_string(),
            ]),
            resources: Some(ResourceRequirements {
                requests: Some(BTreeMap::from([
                    ("cpu".to_string(), Quantity("10m".to_string())),
                    ("memory".to_string(), Quantity("16Mi".to_string())),
                ])),
                limits: Some(BTreeMap::from([
                    ("cpu".to_string(), Quantity("100m".to_string())),
                    ("memory".to_string(), Quantity("64Mi".to_string())),
                ])),
                ..Default::default()
            }),
            security_context: Some(SecurityContext {
                privileged: Some(false),
                allow_privilege_escalation: Some(false),
                capabilities: Some(Capabilities {
                    drop: Some(vec!["ALL".to_string()]),
                    add: None,
                }),
                ..Default::default()
            }),
            ..Default::default()
        })
        .collect();

    let labels = BTreeMap::from([
        (
            LABEL_K8S_NAME.to_string(),
            PREPULL_DAEMONSET_NAME.to_string(),
        ),
        (
            LABEL_K8S_COMPONENT.to_string(),
            COMPONENT_PREPULL.to_string(),
        ),
        (LABEL_K8S_PART_OF.to_string(), "keto".to_string()),
        (
            LABEL_MANAGED_BY.to_string(),
            MANAGED_BY_OPERATOR.to_string(),
        ),
    ]);

    Some(DaemonSet {
        metadata: ObjectMeta {
            name: Some(PREPULL_DAEMONSET_NAME.to_string()),
            namespace: Some(workspaces_namespace.to_string()),
            labels: Some(labels.clone()),
            ..Default::default()
        },
        spec: DaemonSetSpec {
            selector: LabelSelector {
                match_labels: Some(labels.clone()),
                ..Default::default()
            },
            template: k8s_openapi::api::core::v1::PodTemplateSpec {
                metadata: Some(ObjectMeta {
                    labels: Some(labels),
                    ..Default::default()
                }),
                spec: Some(PodSpec {
                    automount_service_account_token: Some(false),
                    enable_service_links: Some(false),
                    termination_grace_period_seconds: Some(1),
                    init_containers: Some(init_containers),
                    containers: vec![Container {
                        name: "pause".to_string(),
                        image: Some(pause_image.to_string()),
                        image_pull_policy: Some("IfNotPresent".to_string()),
                        resources: Some(ResourceRequirements {
                            requests: Some(BTreeMap::from([
                                ("cpu".to_string(), Quantity("5m".to_string())),
                                ("memory".to_string(), Quantity("8Mi".to_string())),
                            ])),
                            limits: Some(BTreeMap::from([
                                ("cpu".to_string(), Quantity("50m".to_string())),
                                ("memory".to_string(), Quantity("32Mi".to_string())),
                            ])),
                            ..Default::default()
                        }),
                        security_context: Some(SecurityContext {
                            privileged: Some(false),
                            allow_privilege_escalation: Some(false),
                            capabilities: Some(Capabilities {
                                drop: Some(vec!["ALL".to_string()]),
                                add: None,
                            }),
                            ..Default::default()
                        }),
                        ..Default::default()
                    }],
                    ..Default::default()
                }),
            },
            ..Default::default()
        },
        ..Default::default()
    })
}
