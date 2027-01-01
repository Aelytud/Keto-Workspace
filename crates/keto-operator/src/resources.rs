use std::collections::BTreeMap;

use k8s_openapi::api::apps::v1::{DaemonSet, DaemonSetSpec};
use k8s_openapi::api::core::v1::{
    Capabilities, Container, EmptyDirVolumeSource, EnvVar, EnvVarSource, HTTPGetAction,
    LocalObjectReference, PersistentVolumeClaim, PersistentVolumeClaimSpec, Pod,
    PodSecurityContext, PodSpec, Probe, ResourceRequirements, Secret, SecretKeySelector,
    SecurityContext, Service, ServicePort, ServiceSpec, TCPSocketAction, Toleration, Volume,
    VolumeMount, VolumeResourceRequirements,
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
    NetworkPolicyMode, PREPULL_DAEMONSET_NAME, PersistenceMode, SecurityPreset, StreamRoutingMode,
    WebRtcConfig, Workspace, WorkspaceNetworkPolicySpec, WorkspaceTemplate, plain_name,
    sanitize_k8s_name,
};
use rand::Rng;

const DISALLOWED_CAPABILITIES: &[&str] = &[
    "ALL",
    "SYS_ADMIN",
    "NET_ADMIN",
    "SYS_MODULE",
    "SYS_PTRACE",
    "SYS_RAWIO",
    "DAC_READ_SEARCH",
];

const S6_DESKTOP_CAPABILITIES: &[&str] = &[
    "CHOWN",
    "SETUID",
    "SETGID",
    "DAC_OVERRIDE",
    "FOWNER",
    "KILL",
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

fn upsert_env(env: &mut Vec<EnvVar>, entry: EnvVar) {
    if let Some(existing) = env.iter_mut().find(|e| e.name == entry.name) {
        *existing = entry;
    } else {
        env.push(entry);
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
    routing_mode: StreamRoutingMode,
) -> Pod {
    let ws_name = ws
        .metadata
        .name
        .as_deref()
        .unwrap_or("workspace")
        .to_string();
    let labels = workspace_labels(ws, system_namespace);

    let mut env: Vec<EnvVar> = Vec::new();
    for e in &tpl.spec.container.env {
        upsert_env(
            &mut env,
            EnvVar {
                name: e.name.clone(),
                value: Some(e.value.clone()),
                value_from: None,
            },
        );
    }

    if routing_mode == StreamRoutingMode::Path && !env.iter().any(|e| e.name == "SUBFOLDER") {
        upsert_env(
            &mut env,
            EnvVar {
                name: "SUBFOLDER".to_string(),
                value: Some(format!("/s/{ws_name}/")),
                value_from: None,
            },
        );
    }

    // Path routing serves the stream on Keto's own origin, so Keto's stream bar drives Selkies over
    // postMessage and Selkies' own sidebar is hidden. A template can still set it explicitly.
    if routing_mode == StreamRoutingMode::Path
        && !env.iter().any(|e| e.name == "SELKIES_UI_SHOW_SIDEBAR")
    {
        upsert_env(
            &mut env,
            EnvVar {
                name: "SELKIES_UI_SHOW_SIDEBAR".to_string(),
                value: Some("false|locked".to_string()),
                value_from: None,
            },
        );
    }

    // Sharp text: full colour resolution and a finer quality than Selkies' defaults. Browsers that
    // cannot decode 4:4:4 fall back to 4:2:0 and get the exact pixels once the picture holds still.
    for (name, value) in [
        ("SELKIES_VIDEO_FULLCOLOR", "true"),
        ("SELKIES_VIDEO_CRF", "20,5-50"),
        ("SELKIES_VIDEO_PAINTOVER_CRF", "10,5-50"),
        ("SELKIES_VIDEO_LOSSLESS_STILL", "true"),
    ] {
        if !env.iter().any(|e| e.name == name) {
            upsert_env(
                &mut env,
                EnvVar {
                    name: name.to_string(),
                    value: Some(value.to_string()),
                    value_from: None,
                },
            );
        }
    }

    if tpl.spec.selkies.token_mode {
        upsert_env(
            &mut env,
            secret_env_var("SELKIES_MASTER_TOKEN", secret_name, "SELKIES_MASTER_TOKEN"),
        );
    } else {
        upsert_env(
            &mut env,
            secret_env_var("CUSTOM_USER", secret_name, "CUSTOM_USER"),
        );
        upsert_env(
            &mut env,
            secret_env_var("PASSWORD", secret_name, "PASSWORD"),
        );
    }

    // Apps with a name of their own for the person, such as games in a LAN, can take it from here.
    upsert_env(
        &mut env,
        EnvVar {
            name: "KETO_USER".to_string(),
            value: Some(plain_name(&ws.spec.owner.username).to_string()),
            value_from: None,
        },
    );
    // Only what the template still offers: a removed choice must not reach the app.
    if let Some(choice) = ws.spec.choice.as_ref().filter(|c| tpl.spec.offers(c)) {
        upsert_env(
            &mut env,
            EnvVar {
                name: "KETO_CHOICE".to_string(),
                value: Some(choice.clone()),
                value_from: None,
            },
        );
    }
    upsert_env(
        &mut env,
        EnvVar {
            name: "SELKIES_ENABLE_WEBRTC".to_string(),
            value: Some((tpl.spec.selkies.webrtc_enabled && webrtc.enabled).to_string()),
            value_from: None,
        },
    );
    if tpl.spec.selkies.webrtc_enabled && webrtc.enabled {
        if let Some(host) = webrtc.turn_server.as_deref().filter(|s| !s.is_empty()) {
            upsert_env(
                &mut env,
                EnvVar {
                    name: "SELKIES_TURN_HOST".to_string(),
                    value: Some(host.to_string()),
                    value_from: None,
                },
            );
            upsert_env(
                &mut env,
                EnvVar {
                    name: "SELKIES_TURN_PORT".to_string(),
                    value: Some(webrtc.turn_port.to_string()),
                    value_from: None,
                },
            );
            upsert_env(
                &mut env,
                EnvVar {
                    name: "SELKIES_TURN_PROTOCOL".to_string(),
                    value: Some(webrtc.turn_protocol.clone()),
                    value_from: None,
                },
            );
        }
        if webrtc
            .turn_shared_secret
            .as_deref()
            .is_some_and(|s| !s.is_empty())
        {
            upsert_env(
                &mut env,
                secret_env_var(
                    "SELKIES_TURN_SHARED_SECRET",
                    secret_name,
                    "SELKIES_TURN_SHARED_SECRET",
                ),
            );
        }
        if webrtc
            .turn_username
            .as_deref()
            .is_some_and(|s| !s.is_empty())
        {
            upsert_env(
                &mut env,
                secret_env_var(
                    "SELKIES_TURN_USERNAME",
                    secret_name,
                    "SELKIES_TURN_USERNAME",
                ),
            );
        }
    }
    upsert_env(
        &mut env,
        EnvVar {
            name: "SELKIES_ENCODER".to_string(),
            value: Some(tpl.spec.selkies.default_codec.clone()),
            value_from: None,
        },
    );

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

    let sec = &tpl.spec.container.security;
    let mut safe_add_caps = Vec::new();
    if sec.preset == SecurityPreset::S6Desktop {
        for cap in S6_DESKTOP_CAPABILITIES {
            safe_add_caps.push((*cap).to_string());
        }
    }
    for cap in &sec.add_capabilities {
        let upper = cap.trim().to_ascii_uppercase();
        if !upper.is_empty()
            && !DISALLOWED_CAPABILITIES.contains(&upper.as_str())
            && !safe_add_caps.contains(&upper)
        {
            safe_add_caps.push(upper);
        }
    }

    let (run_as_non_root, run_as_user, run_as_group, fs_group) = match sec.preset {
        SecurityPreset::NonRoot => (
            sec.run_as_non_root.or(Some(true)),
            sec.run_as_user.or(Some(1000)),
            sec.run_as_group.or(Some(1000)),
            sec.fs_group.or(Some(1000)),
        ),
        SecurityPreset::S6Desktop | SecurityPreset::Custom => (
            sec.run_as_non_root,
            sec.run_as_user,
            sec.run_as_group,
            sec.fs_group
                .or_else(|| (sec.run_as_non_root == Some(true)).then_some(1000)),
        ),
    };

    let security_context = SecurityContext {
        privileged: Some(false),
        allow_privilege_escalation: Some(sec.allow_privilege_escalation),
        run_as_non_root,
        run_as_user,
        run_as_group,
        capabilities: Some(Capabilities {
            drop: Some(vec!["ALL".to_string()]),
            add: (!safe_add_caps.is_empty()).then_some(safe_add_caps),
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

    let mut volume_mounts = vec![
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
    let mut volumes = vec![shm_volume, data_volume];
    for (idx, extra) in tpl.spec.volumes.iter().enumerate() {
        let name = format!("extra-{idx}");
        volumes.push(Volume {
            name: name.clone(),
            persistent_volume_claim: Some(
                k8s_openapi::api::core::v1::PersistentVolumeClaimVolumeSource {
                    claim_name: extra.claim_name.clone(),
                    read_only: Some(extra.read_only),
                },
            ),
            ..Default::default()
        });
        volume_mounts.push(VolumeMount {
            name,
            mount_path: extra.mount_path.clone(),
            read_only: Some(extra.read_only),
            ..Default::default()
        });
    }

    let selkies_port = i32::from(tpl.spec.selkies.port);
    let readiness_probe = match tpl
        .spec
        .selkies
        .readiness_http_path
        .as_deref()
        .map(str::trim)
        .filter(|p| !p.is_empty())
    {
        Some(path) => Probe {
            http_get: Some(HTTPGetAction {
                path: Some(path.to_string()),
                port: IntOrString::Int(selkies_port),
                scheme: Some(
                    if tpl.spec.selkies.upstream_tls {
                        "HTTPS"
                    } else {
                        "HTTP"
                    }
                    .to_string(),
                ),
                ..Default::default()
            }),
            initial_delay_seconds: Some(3),
            period_seconds: Some(3),
            timeout_seconds: Some(2),
            failure_threshold: Some(30),
            ..Default::default()
        },
        None => Probe {
            tcp_socket: Some(TCPSocketAction {
                port: IntOrString::Int(selkies_port),
                host: None,
            }),
            initial_delay_seconds: Some(2),
            period_seconds: Some(3),
            timeout_seconds: Some(2),
            failure_threshold: Some(30),
            ..Default::default()
        },
    };

    let liveness_probe = tpl.spec.selkies.liveness_probe_enabled.then(|| Probe {
        tcp_socket: Some(TCPSocketAction {
            port: IntOrString::Int(selkies_port),
            host: None,
        }),
        initial_delay_seconds: Some(30),
        period_seconds: Some(15),
        timeout_seconds: Some(3),
        failure_threshold: Some(5),
        ..Default::default()
    });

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
        liveness_probe,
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

    let image_pull_secrets = if tpl.spec.container.image_pull_secrets.is_empty() {
        None
    } else {
        Some(
            tpl.spec
                .container
                .image_pull_secrets
                .iter()
                .map(|name| LocalObjectReference { name: name.clone() })
                .collect(),
        )
    };

    Pod {
        metadata: ObjectMeta {
            name: Some(ws_name),
            namespace: Some(workspaces_namespace.to_string()),
            labels: Some(labels),
            annotations: (!tpl.spec.pod_annotations.is_empty())
                .then(|| tpl.spec.pod_annotations.clone()),
            ..Default::default()
        },
        spec: Some(PodSpec {
            automount_service_account_token: Some(false),
            enable_service_links: Some(false),
            restart_policy: Some("Never".to_string()),
            image_pull_secrets,
            security_context: Some(PodSecurityContext {
                fs_group,
                seccomp_profile: Some(k8s_openapi::api::core::v1::SeccompProfile {
                    type_: "RuntimeDefault".to_string(),
                    localhost_profile: None,
                }),
                ..Default::default()
            }),
            containers: vec![container],
            volumes: Some(volumes),
            runtime_class_name: tpl
                .spec
                .resources
                .runtime_class_name
                .clone()
                .filter(|c| !c.is_empty()),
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
    let annotations = tpl
        .spec
        .selkies
        .upstream_tls
        .then(|| BTreeMap::from([("keto.io/upstream-tls".to_string(), "true".to_string())]));

    Service {
        metadata: ObjectMeta {
            name: Some(ws_name.clone()),
            namespace: Some(workspaces_namespace.to_string()),
            labels: Some(workspace_labels(ws, system_namespace)),
            annotations,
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
/// Ingress is unconditionally restricted exclusively to `keto-proxy` and `keto-server` Pods in `system_namespace`.
#[must_use]
pub fn build_network_policy(
    ws: &Workspace,
    tpl: &WorkspaceTemplate,
    policy: &WorkspaceNetworkPolicySpec,
    system_namespace: &str,
    workspaces_namespace: &str,
    webrtc: &WebRtcConfig,
) -> NetworkPolicy {
    let ws_name = ws
        .metadata
        .name
        .as_deref()
        .unwrap_or("workspace")
        .to_string();
    let selkies_port = i32::from(tpl.spec.selkies.port);

    let system_peer = |component: &str| NetworkPolicyPeer {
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
                component.to_string(),
            )])),
            ..Default::default()
        }),
        ..Default::default()
    };

    let ingress_rule = NetworkPolicyIngressRule {
        from: Some(vec![system_peer(COMPONENT_PROXY), system_peer("server")]),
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
            if tpl.spec.selkies.webrtc_enabled && webrtc.enabled {
                egress_rules.push(coturn_egress_rule(system_namespace, webrtc.turn_port));
            }
            egress_rules.extend(internet_egress_rules(&policy.blocked_cidrs));
        }
        NetworkPolicyMode::CustomEgress => {
            if policy.allow_dns {
                egress_rules.push(dns_egress_rule());
            }
            if tpl.spec.selkies.webrtc_enabled && webrtc.enabled {
                egress_rules.push(coturn_egress_rule(system_namespace, webrtc.turn_port));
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

fn coturn_egress_rule(system_namespace: &str, turn_port: u16) -> NetworkPolicyEgressRule {
    NetworkPolicyEgressRule {
        to: Some(vec![NetworkPolicyPeer {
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
                    "coturn".to_string(),
                )])),
                ..Default::default()
            }),
            ..Default::default()
        }]),
        ports: Some(vec![
            NetworkPolicyPort {
                protocol: Some("UDP".to_string()),
                port: Some(IntOrString::Int(i32::from(turn_port))),
                ..Default::default()
            },
            NetworkPolicyPort {
                protocol: Some("TCP".to_string()),
                port: Some(IntOrString::Int(i32::from(turn_port))),
                ..Default::default()
            },
        ]),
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
            NetworkPolicyPort {
                protocol: Some("UDP".to_string()),
                port: Some(IntOrString::Int(5353)),
                ..Default::default()
            },
            NetworkPolicyPort {
                protocol: Some("TCP".to_string()),
                port: Some(IntOrString::Int(5353)),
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

/// Builds one isolated prepuller `DaemonSet` per `prepull: true` template, preserving each
/// template's `nodeSelector`, `tolerations`, and `imagePullSecrets` so a broken image or GPU taint
/// never stalls unrelated templates.
#[must_use]
pub fn build_prepull_daemonsets(
    templates: &[WorkspaceTemplate],
    workspaces_namespace: &str,
    pause_image: &str,
) -> Vec<DaemonSet> {
    let mut out = Vec::new();
    for tpl in templates {
        if !tpl.spec.prepull || tpl.spec.container.image.trim().is_empty() {
            continue;
        }
        let Some(tpl_name) = tpl.metadata.name.as_deref() else {
            continue;
        };
        let ds_name = sanitize_k8s_name(&format!("{PREPULL_DAEMONSET_NAME}-{tpl_name}"));
        let labels = BTreeMap::from([
            (LABEL_K8S_NAME.to_string(), ds_name.clone()),
            (
                LABEL_K8S_COMPONENT.to_string(),
                COMPONENT_PREPULL.to_string(),
            ),
            (LABEL_K8S_PART_OF.to_string(), "keto".to_string()),
            (
                LABEL_MANAGED_BY.to_string(),
                MANAGED_BY_OPERATOR.to_string(),
            ),
            ("keto.io/prepull-template".to_string(), tpl_name.to_string()),
        ]);

        let init_container = Container {
            name: "prepull".to_string(),
            image: Some(tpl.spec.container.image.clone()),
            image_pull_policy: Some(tpl.spec.container.image_pull_policy.clone()),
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
        };

        let node_selector = (!tpl.spec.resources.node_selector.is_empty())
            .then(|| tpl.spec.resources.node_selector.clone());
        let tolerations = (!tpl.spec.resources.tolerations.is_empty()).then(|| {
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
                .collect()
        });
        let image_pull_secrets = (!tpl.spec.container.image_pull_secrets.is_empty()).then(|| {
            tpl.spec
                .container
                .image_pull_secrets
                .iter()
                .map(|name| LocalObjectReference { name: name.clone() })
                .collect()
        });

        out.push(DaemonSet {
            metadata: ObjectMeta {
                name: Some(ds_name),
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
                        node_selector,
                        tolerations,
                        image_pull_secrets,
                        init_containers: Some(vec![init_container]),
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
        });
    }
    out
}
