pub mod leader;
pub mod lifecycle;
pub mod metrics;
pub mod reconciler;
pub mod resources;

pub use reconciler::run_operator;

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use chrono::{Duration, Utc};
    use k8s_openapi::api::core::v1::{
        ContainerState, ContainerStateRunning, ContainerStateWaiting, ContainerStatus, Pod,
        PodStatus,
    };
    use k8s_openapi::apimachinery::pkg::apis::meta::v1::ObjectMeta;
    use keto_core::{
        AccessSpec, ContainerSecuritySpec, ContainerSpec, CustomEgressRule, DesiredState, GpuSpec,
        LifecycleSpec, NetworkPolicyMode, PersistenceMode, PersistenceSpec, PortSpec,
        ResourceQuantities, SecurityPreset, SelkiesSpec, StreamRoutingMode, Workspace,
        WorkspaceNetworkPolicySpec, WorkspaceOwner, WorkspacePhase, WorkspaceResourcesSpec,
        WorkspaceSpec, WorkspaceStatus, WorkspaceTemplate, WorkspaceTemplateSpec,
        default_blocked_cidrs,
    };

    use crate::lifecycle::{derive_phase, derive_phase_and_reason, evaluate_timeouts};
    use crate::resources::{
        build_network_policy, build_pod, build_prepull_daemonsets, build_pvc, build_service,
        build_session_secret, generate_session_secret, pvc_name_for, secret_name_for,
    };
    use keto_core::WebRtcConfig;

    fn sample_template(persistent: bool, token_mode: bool) -> WorkspaceTemplate {
        WorkspaceTemplate {
            metadata: ObjectMeta {
                name: Some("debian-desktop".to_string()),
                namespace: Some("keto-system".to_string()),
                ..Default::default()
            },
            spec: WorkspaceTemplateSpec {
                display_name: "Debian Desktop".to_string(),
                description: None,
                category: "Desktop".to_string(),
                icon: None,
                tags: vec![],
                sort_order: 1,
                container: ContainerSpec {
                    image: "lscr.io/linuxserver/webtop:debian-xfce".to_string(),
                    image_pull_policy: "IfNotPresent".to_string(),
                    image_pull_secrets: vec![],
                    shm_size: "1Gi".to_string(),
                    command: vec![],
                    args: vec![],
                    env: vec![],
                    security: ContainerSecuritySpec {
                        preset: SecurityPreset::Custom,
                        allow_privilege_escalation: false,
                        run_as_non_root: None,
                        run_as_user: None,
                        run_as_group: None,
                        fs_group: None,
                        add_capabilities: vec![
                            "CHOWN".to_string(),
                            "SYS_ADMIN".to_string(), // must be stripped!
                        ],
                    },
                },
                selkies: SelkiesSpec {
                    port: 3000,
                    token_mode,
                    webrtc_enabled: false,
                    default_codec: "h264".to_string(),
                    multi_monitor: true,
                    upstream_tls: false,
                    readiness_http_path: None,
                    liveness_probe_enabled: false,
                },
                persistence: PersistenceSpec {
                    mode: if persistent {
                        PersistenceMode::Persistent
                    } else {
                        PersistenceMode::Ephemeral
                    },
                    storage_class_name: Some("longhorn-fast".to_string()),
                    size: "20Gi".to_string(),
                    mount_path: "/config".to_string(),
                    allow_user_reset: true,
                },
                resources: WorkspaceResourcesSpec {
                    requests: ResourceQuantities {
                        cpu: "500m".to_string(),
                        memory: "1Gi".to_string(),
                    },
                    limits: ResourceQuantities {
                        cpu: "4".to_string(),
                        memory: "8Gi".to_string(),
                    },
                    gpu: Some(GpuSpec {
                        resource_name: "nvidia.com/gpu".to_string(),
                        count: 1,
                    }),
                    node_selector: BTreeMap::from([(
                        "accelerator".to_string(),
                        "nvidia-gpu".to_string(),
                    )]),
                    tolerations: vec![],
                    runtime_class_name: None,
                },
                prepull: true,
                lifecycle: LifecycleSpec::default(),
                access: AccessSpec::default(),
                network_policy_ref: Some("internet-only".to_string()),
                pod_annotations: BTreeMap::new(),
                volumes: vec![],
                choices: vec![],
            },
        }
    }

    fn sample_workspace(ephemeral: bool) -> Workspace {
        Workspace {
            metadata: ObjectMeta {
                name: Some("ws-alice-debian-a1b2".to_string()),
                namespace: Some("keto-system".to_string()),
                ..Default::default()
            },
            spec: WorkspaceSpec {
                template_ref: "debian-desktop".to_string(),
                owner: WorkspaceOwner {
                    uid: "u-1".to_string(),
                    username: "alice".to_string(),
                },
                desired_state: DesiredState::Running,
                ephemeral,
                pvc_name: if ephemeral {
                    None
                } else {
                    Some("pvc-alice-debian-desktop".to_string())
                },
                shares: vec![],
                extend_nonce: None,
                choice: None,
                guest: None,
            },
            status: None,
        }
    }

    #[test]
    fn hardened_pod_and_pvc_and_secret_generation() {
        let tpl = sample_template(true, false);
        let ws = sample_workspace(false);
        let secret_name = secret_name_for("ws-alice-debian-a1b2");

        let pod = build_pod(
            &ws,
            &tpl,
            &secret_name,
            "keto-system",
            "keto-workspaces",
            &WebRtcConfig::default(),
            StreamRoutingMode::Subdomain,
        );
        let spec = pod.spec.unwrap();
        assert_eq!(spec.automount_service_account_token, Some(false));
        assert_eq!(spec.enable_service_links, Some(false));
        let container = &spec.containers[0];
        let sc = container.security_context.as_ref().unwrap();
        assert_eq!(sc.privileged, Some(false));
        assert_eq!(sc.allow_privilege_escalation, Some(false));
        let caps = sc.capabilities.as_ref().unwrap();
        assert_eq!(caps.drop.as_deref(), Some(&["ALL".to_string()][..]));
        // CHOWN allowed, SYS_ADMIN stripped!
        assert_eq!(caps.add.as_deref(), Some(&["CHOWN".to_string()][..]));

        // GPU resource attached
        let reqs = container
            .resources
            .as_ref()
            .unwrap()
            .requests
            .as_ref()
            .unwrap();
        assert_eq!(reqs.get("nvidia.com/gpu").unwrap().0, "1");

        // PVC volume attached for persistent workspace
        let volumes = spec.volumes.unwrap();
        let data_vol = volumes.iter().find(|v| v.name == "workspace-data").unwrap();
        assert_eq!(
            data_vol
                .persistent_volume_claim
                .as_ref()
                .unwrap()
                .claim_name,
            "pvc-alice-debian-desktop"
        );
        let shm_vol = volumes.iter().find(|v| v.name == "dshm").unwrap();
        assert_eq!(
            shm_vol.empty_dir.as_ref().unwrap().medium.as_deref(),
            Some("Memory")
        );

        // PVC has NO Pod ownerReference
        let pvc = build_pvc(&ws, &tpl, "keto-system", "keto-workspaces");
        assert!(pvc.metadata.owner_references.is_none());
        assert_eq!(
            pvc.metadata.name.as_deref(),
            Some(pvc_name_for(&ws).as_str())
        );

        // Basic Auth secret vs Token Mode secret
        let tok = generate_session_secret();
        assert_eq!(tok.len(), 64);
        let sec = build_session_secret(
            &ws,
            &tpl,
            &tok,
            "keto-system",
            "keto-workspaces",
            &WebRtcConfig::default(),
        );
        let sd = sec.string_data.unwrap();
        assert_eq!(sd.get("CUSTOM_USER").map(String::as_str), Some("keto"));
        assert_eq!(sd.get("PASSWORD").map(String::as_str), Some(tok.as_str()));
        assert!(!sd.contains_key("SELKIES_TURN_SHARED_SECRET"));

        let tpl_token = sample_template(false, true);
        let sec_tok = build_session_secret(
            &ws,
            &tpl_token,
            &tok,
            "keto-system",
            "keto-workspaces",
            &WebRtcConfig::default(),
        );
        assert_eq!(
            sec_tok
                .string_data
                .unwrap()
                .get("SELKIES_MASTER_TOKEN")
                .map(String::as_str),
            Some(tok.as_str())
        );

        // Service targets port 3000
        let svc = build_service(&ws, &tpl, "keto-system", "keto-workspaces");
        assert_eq!(svc.spec.unwrap().ports.unwrap()[0].port, 3000);
    }

    #[test]
    fn runtime_class_annotations_and_extra_volumes_reach_the_pod() {
        let build = |tpl: &WorkspaceTemplate| {
            build_pod(
                &sample_workspace(false),
                tpl,
                "s",
                "keto-system",
                "keto-workspaces",
                &WebRtcConfig::default(),
                StreamRoutingMode::Path,
            )
        };
        let mut tpl = sample_template(true, false);
        let plain = build(&tpl);
        assert!(plain.metadata.annotations.is_none());
        let plain = plain.spec.unwrap();
        assert!(plain.runtime_class_name.is_none());
        assert_eq!(plain.volumes.unwrap().len(), 2);

        tpl.spec.resources.runtime_class_name = Some("nvidia".to_string());
        tpl.spec.pod_annotations = BTreeMap::from([(
            "k8s.v1.cni.cncf.io/networks".to_string(),
            "game-lan".to_string(),
        )]);
        tpl.spec.volumes =
            vec![serde_json::from_str(r#"{"claimName": "games", "mountPath": "/games"}"#).unwrap()];
        let pod = build(&tpl);
        assert_eq!(
            pod.metadata.annotations.unwrap()["k8s.v1.cni.cncf.io/networks"],
            "game-lan"
        );
        let spec = pod.spec.unwrap();
        assert_eq!(spec.runtime_class_name.as_deref(), Some("nvidia"));
        let volumes = spec.volumes.unwrap();
        let claim = volumes[2].persistent_volume_claim.as_ref().unwrap();
        assert_eq!(claim.claim_name, "games");
        assert_eq!(claim.read_only, Some(true));
        let mounts = spec.containers[0].volume_mounts.as_ref().unwrap();
        assert_eq!(mounts[2].name, volumes[2].name);
        assert_eq!(mounts[2].mount_path, "/games");
        assert_eq!(mounts[2].read_only, Some(true));
    }

    #[test]
    fn only_an_offered_choice_reaches_the_app() {
        let mut tpl = sample_template(true, false);
        let mut ws = sample_workspace(false);
        ws.spec.choice = Some("edain".to_string());
        let choice = |ws: &Workspace, tpl: &WorkspaceTemplate| {
            build_pod(
                ws,
                tpl,
                "s",
                "keto-system",
                "keto-workspaces",
                &WebRtcConfig::default(),
                StreamRoutingMode::Path,
            )
            .spec
            .unwrap()
            .containers[0]
                .env
                .as_ref()
                .unwrap()
                .iter()
                .find(|e| e.name == "KETO_CHOICE")
                .and_then(|e| e.value.clone())
        };
        assert_eq!(choice(&ws, &tpl), None);
        tpl.spec.choices =
            vec![serde_json::from_str(r#"{"id": "edain", "name": "Edain"}"#).unwrap()];
        assert_eq!(choice(&ws, &tpl).as_deref(), Some("edain"));
    }

    #[test]
    fn network_policy_modes_enforce_proxy_ingress_and_egress_rules() {
        let tpl = sample_template(false, false);
        let ws = sample_workspace(true);

        // Airgapped blocks all egress
        let airgapped = WorkspaceNetworkPolicySpec {
            mode: NetworkPolicyMode::Airgapped,
            allow_dns: true,
            blocked_cidrs: vec![],
            allowed_egress: vec![],
            allow_internet_in_custom_mode: false,
        };
        let np_air = build_network_policy(
            &ws,
            &tpl,
            &airgapped,
            "keto-system",
            "keto-workspaces",
            &WebRtcConfig::default(),
        );
        let spec_air = np_air.spec.unwrap();
        assert_eq!(
            spec_air.egress.unwrap(),
            [] as [k8s_openapi::api::networking::v1::NetworkPolicyEgressRule; 0]
        );
        assert_eq!(spec_air.ingress.unwrap()[0].from.as_ref().unwrap().len(), 2);

        // InternetOnly splits IPv4 and IPv6 blocked CIDRs properly + DNS rule
        let internet = WorkspaceNetworkPolicySpec {
            mode: NetworkPolicyMode::InternetOnly,
            allow_dns: true,
            blocked_cidrs: default_blocked_cidrs(),
            allowed_egress: vec![],
            allow_internet_in_custom_mode: true,
        };
        let np_net = build_network_policy(
            &ws,
            &tpl,
            &internet,
            "keto-system",
            "keto-workspaces",
            &WebRtcConfig::default(),
        );
        let egress_net = np_net.spec.unwrap().egress.unwrap();
        assert_eq!(egress_net.len(), 3); // DNS + 0.0.0.0/0 + ::/0

        // CustomEgress adds explicit CIDR rules
        let custom = WorkspaceNetworkPolicySpec {
            mode: NetworkPolicyMode::CustomEgress,
            allow_dns: true,
            blocked_cidrs: default_blocked_cidrs(),
            allowed_egress: vec![CustomEgressRule {
                cidr: "192.168.50.10/32".to_string(),
                ports: vec![PortSpec {
                    protocol: "tcp".to_string(),
                    port: 443,
                }],
            }],
            allow_internet_in_custom_mode: false,
        };
        let np_custom = build_network_policy(
            &ws,
            &tpl,
            &custom,
            "keto-system",
            "keto-workspaces",
            &WebRtcConfig::default(),
        );
        let egress_custom = np_custom.spec.unwrap().egress.unwrap();
        assert_eq!(egress_custom.len(), 2); // DNS + custom CIDR
    }

    #[test]
    fn prepull_daemonsets_isolate_templates_and_preserve_scheduling() {
        let mut t1 = sample_template(false, false);
        t1.metadata.name = Some("t1".to_string());
        let mut t2 = sample_template(false, false);
        t2.metadata.name = Some("t2".to_string());
        let mut t3 = sample_template(false, false);
        t3.metadata.name = Some("t3".to_string());
        t3.spec.prepull = false;
        t3.spec.container.image = "other:latest".to_string();

        let dss = build_prepull_daemonsets(&[t1, t2, t3], "keto-workspaces", "pause:3.10");
        assert_eq!(dss.len(), 2);
        assert_eq!(
            dss[0].metadata.name.as_deref(),
            Some("keto-image-prepuller-t1")
        );
        assert!(
            dss[0]
                .spec
                .template
                .spec
                .as_ref()
                .unwrap()
                .node_selector
                .is_some()
        );
    }

    #[test]
    fn lifecycle_phases_and_timeouts() {
        let tpl = sample_template(false, false);
        let mut ws = sample_workspace(true);
        let now = Utc::now();

        // PullingImage detection
        let pulling_pod = Pod {
            status: Some(PodStatus {
                phase: Some("Pending".to_string()),
                container_statuses: Some(vec![ContainerStatus {
                    name: "workspace".to_string(),
                    ready: false,
                    state: Some(ContainerState {
                        waiting: Some(ContainerStateWaiting {
                            reason: Some("ContainerCreating".to_string()),
                            ..Default::default()
                        }),
                        ..Default::default()
                    }),
                    ..Default::default()
                }]),
                ..Default::default()
            }),
            ..Default::default()
        };
        assert_eq!(
            derive_phase(&ws, Some(&pulling_pod), WorkspacePhase::Pending),
            WorkspacePhase::PullingImage
        );

        // Ready detection
        let ready_pod = Pod {
            status: Some(PodStatus {
                phase: Some("Running".to_string()),
                container_statuses: Some(vec![ContainerStatus {
                    name: "workspace".to_string(),
                    ready: true,
                    state: Some(ContainerState {
                        running: Some(ContainerStateRunning::default()),
                        ..Default::default()
                    }),
                    ..Default::default()
                }]),
                ..Default::default()
            }),
            ..Default::default()
        };
        assert_eq!(
            derive_phase(&ws, Some(&ready_pod), WorkspacePhase::Starting),
            WorkspacePhase::Ready
        );

        // The same pod on its way out must not count as this session.
        let mut leaving_pod = ready_pod.clone();
        leaving_pod.metadata.deletion_timestamp =
            Some(k8s_openapi::apimachinery::pkg::apis::meta::v1::Time(
                k8s_openapi::jiff::Timestamp::UNIX_EPOCH,
            ));
        assert_eq!(
            derive_phase(&ws, Some(&leaving_pod), WorkspacePhase::Pending),
            WorkspacePhase::Pending
        );

        // Active connections clear idleShutdownAt
        ws.status = Some(WorkspaceStatus {
            phase: WorkspacePhase::Ready,
            active_connections: 1,
            started_at: Some(now - Duration::minutes(5)),
            idle_shutdown_at: Some(now + Duration::minutes(1)),
            ..Default::default()
        });
        let eval_active = evaluate_timeouts(&ws, &tpl, WorkspacePhase::Ready, now, 30);
        assert!(!eval_active.should_stop);
        assert!(eval_active.next_idle_shutdown_at.is_none());

        // Zero active connections past idleTimeout triggers stop
        ws.status = Some(WorkspaceStatus {
            phase: WorkspacePhase::Ready,
            active_connections: 0,
            started_at: Some(now - Duration::minutes(40)),
            last_activity_at: Some(now - Duration::minutes(31)),
            ..Default::default()
        });
        let eval_idle = evaluate_timeouts(&ws, &tpl, WorkspacePhase::Ready, now, 30);
        assert!(eval_idle.should_stop);

        // A new run must never inherit an expired activity timestamp from the old pod.
        ws.status = Some(WorkspaceStatus {
            started_at: Some(now),
            last_activity_at: Some(now - Duration::hours(6)),
            ..Default::default()
        });
        assert!(!evaluate_timeouts(&ws, &tpl, WorkspacePhase::Ready, now, 30).should_stop);

        // Startup timeout marks Failed when never ready, but does NOT fire after ready_at is set
        ws.status = Some(WorkspaceStatus {
            phase: WorkspacePhase::PullingImage,
            started_at: Some(now - Duration::minutes(5)),
            ..Default::default()
        });
        let eval_startup = evaluate_timeouts(&ws, &tpl, WorkspacePhase::PullingImage, now, 30);
        assert!(eval_startup.mark_failed);

        ws.status = Some(WorkspaceStatus {
            phase: WorkspacePhase::Starting,
            started_at: Some(now - Duration::minutes(5)),
            ready_at: Some(now - Duration::minutes(4)),
            ..Default::default()
        });
        let eval_blip = evaluate_timeouts(&ws, &tpl, WorkspacePhase::Starting, now, 30);
        assert!(!eval_blip.mark_failed);

        // Failed phase does not compute idle shutdown
        ws.status = Some(WorkspaceStatus {
            phase: WorkspacePhase::Failed,
            started_at: Some(now - Duration::minutes(5)),
            ..Default::default()
        });
        let eval_failed = evaluate_timeouts(&ws, &tpl, WorkspacePhase::Failed, now, 30);
        assert!(!eval_failed.should_stop);
        assert!(eval_failed.next_idle_shutdown_at.is_none());

        // ImagePullBackOff surfaces real pull error message
        let pull_err_pod = Pod {
            status: Some(PodStatus {
                phase: Some("Pending".to_string()),
                container_statuses: Some(vec![ContainerStatus {
                    name: "workspace".to_string(),
                    ready: false,
                    state: Some(ContainerState {
                        waiting: Some(ContainerStateWaiting {
                            reason: Some("ImagePullBackOff".to_string()),
                            message: Some("Back-off pulling image \"bad:tag\"".to_string()),
                        }),
                        ..Default::default()
                    }),
                    ..Default::default()
                }]),
                ..Default::default()
            }),
            ..Default::default()
        };
        let (p_phase, p_reason, p_msg) =
            derive_phase_and_reason(&ws, Some(&pull_err_pod), WorkspacePhase::Pending);
        assert_eq!(p_phase, WorkspacePhase::PullingImage);
        assert_eq!(p_reason, "ImagePullBackOff");
        assert!(p_msg.contains("bad:tag"));
    }

    #[test]
    fn webrtc_turn_config_injected_only_when_enabled() {
        let mut tpl = sample_template(false, false);
        tpl.spec.selkies.webrtc_enabled = true;
        let ws = sample_workspace(true);
        let secret_name = secret_name_for("ws-alice-debian-a1b2");

        let webrtc = WebRtcConfig {
            enabled: true,
            turn_server: Some("turn.example.com".to_string()),
            turn_port: 3478,
            turn_protocol: "udp".to_string(),
            turn_username: Some("keto".to_string()),
            turn_shared_secret: Some("turn-secret".to_string()),
        };

        let sec = build_session_secret(&ws, &tpl, "tok", "keto-system", "keto-workspaces", &webrtc);
        let sd = sec.string_data.unwrap();
        assert_eq!(
            sd.get("SELKIES_TURN_SHARED_SECRET").map(String::as_str),
            Some("turn-secret")
        );
        assert_eq!(
            sd.get("SELKIES_TURN_USERNAME").map(String::as_str),
            Some("keto")
        );

        let pod = build_pod(
            &ws,
            &tpl,
            &secret_name,
            "keto-system",
            "keto-workspaces",
            &webrtc,
            StreamRoutingMode::Path,
        );
        let env = pod.spec.unwrap().containers[0].env.clone().unwrap();
        assert_eq!(
            env.iter()
                .find(|e| e.name == "SUBFOLDER")
                .and_then(|e| e.value.as_deref()),
            Some("/s/ws-alice-debian-a1b2/")
        );
        assert_eq!(
            env.iter()
                .find(|e| e.name == "SELKIES_UI_SHOW_SIDEBAR")
                .and_then(|e| e.value.as_deref()),
            Some("false|locked")
        );
        assert_eq!(
            env.iter()
                .find(|e| e.name == "SELKIES_VIDEO_FULLCOLOR")
                .and_then(|e| e.value.as_deref()),
            Some("true")
        );
        assert_eq!(
            env.iter()
                .find(|e| e.name == "SELKIES_TURN_HOST")
                .and_then(|e| e.value.as_deref()),
            Some("turn.example.com")
        );
        let secret_env = env
            .iter()
            .find(|e| e.name == "SELKIES_TURN_SHARED_SECRET")
            .unwrap();
        assert!(secret_env.value.is_none());
        assert_eq!(
            secret_env
                .value_from
                .as_ref()
                .unwrap()
                .secret_key_ref
                .as_ref()
                .unwrap()
                .key,
            "SELKIES_TURN_SHARED_SECRET"
        );
    }

    #[test]
    fn lease_expiration_checks_holder_and_renew_time() {
        use k8s_openapi::api::coordination::v1::{Lease, LeaseSpec};
        use k8s_openapi::apimachinery::pkg::apis::meta::v1::MicroTime;
        use k8s_openapi::jiff::Timestamp;

        let now = Timestamp::from_second(1_700_000_030).unwrap();
        let fresh_lease = Lease {
            spec: Some(LeaseSpec {
                holder_identity: Some("op-1".to_string()),
                lease_duration_seconds: Some(30),
                renew_time: Some(MicroTime(Timestamp::from_second(1_700_000_020).unwrap())),
                ..Default::default()
            }),
            ..Default::default()
        };
        assert!(!crate::leader::is_lease_expired(&fresh_lease, now));
        assert!(crate::leader::is_held_by(&fresh_lease, "op-1", now));
        assert!(!crate::leader::is_held_by(&fresh_lease, "op-2", now));

        let expired_lease = Lease {
            spec: Some(LeaseSpec {
                holder_identity: Some("op-1".to_string()),
                lease_duration_seconds: Some(30),
                renew_time: Some(MicroTime(Timestamp::from_second(1_700_000_000).unwrap())),
                ..Default::default()
            }),
            ..Default::default()
        };
        assert!(crate::leader::is_lease_expired(&expired_lease, now));
    }
}
