use std::time::Duration;

use k8s_openapi::api::coordination::v1::{Lease, LeaseSpec};
use k8s_openapi::apimachinery::pkg::apis::meta::v1::{MicroTime, ObjectMeta};
use k8s_openapi::jiff::Timestamp;
use kronos_http::CancellationToken;
use kube::Client;
use kube::api::{Api, PostParams};
use rand::Rng;
use tracing::{info, warn};

use keto_core::LeaderElectionConfig;

/// Resolves a stable holder identity for leader election (`POD_NAME` / `HOSTNAME` or random fallback).
#[must_use]
pub fn resolve_holder_identity(cfg: &LeaderElectionConfig) -> String {
    if let Some(id) = cfg.identity.as_deref().filter(|s| !s.trim().is_empty()) {
        return id.trim().to_string();
    }
    if let Ok(pod) = std::env::var("POD_NAME")
        && !pod.trim().is_empty()
    {
        return pod;
    }
    if let Ok(host) = std::env::var("HOSTNAME")
        && !host.trim().is_empty()
    {
        return host;
    }
    let mut bytes = [0u8; 4];
    rand::rng().fill_bytes(&mut bytes);
    format!(
        "keto-operator-{:02x}{:02x}{:02x}{:02x}",
        bytes[0], bytes[1], bytes[2], bytes[3]
    )
}

/// Checks whether a Kubernetes `Lease` is currently expired at `now`.
#[must_use]
pub fn is_lease_expired(lease: &Lease, now: Timestamp) -> bool {
    let Some(spec) = lease.spec.as_ref() else {
        return true;
    };
    let Some(holder) = spec.holder_identity.as_deref().filter(|h| !h.is_empty()) else {
        return true;
    };
    let _ = holder;

    let Some(renew_time) = spec.renew_time.as_ref() else {
        return true;
    };
    let duration_secs = i64::from(spec.lease_duration_seconds.unwrap_or(30).max(1));
    let elapsed_secs = now.as_second() - renew_time.0.as_second();
    elapsed_secs >= duration_secs
}

/// Checks whether `lease` is currently held by `identity` and still valid.
#[must_use]
pub fn is_held_by(lease: &Lease, identity: &str, now: Timestamp) -> bool {
    let Some(spec) = lease.spec.as_ref() else {
        return false;
    };
    spec.holder_identity.as_deref() == Some(identity) && !is_lease_expired(lease, now)
}

/// Attempts once to acquire or renew `config.lease_name` in `namespace` for `identity`.
pub async fn try_acquire_or_renew(
    client: &Client,
    namespace: &str,
    config: &LeaderElectionConfig,
    identity: &str,
) -> Result<bool, kube::Error> {
    let api: Api<Lease> = Api::namespaced(client.clone(), namespace);
    let now = Timestamp::now();
    let duration_secs = config.lease_duration_secs.max(5);

    match api.get_opt(&config.lease_name).await? {
        None => {
            let lease = Lease {
                metadata: ObjectMeta {
                    name: Some(config.lease_name.clone()),
                    namespace: Some(namespace.to_string()),
                    ..Default::default()
                },
                spec: Some(LeaseSpec {
                    holder_identity: Some(identity.to_string()),
                    lease_duration_seconds: Some(duration_secs),
                    acquire_time: Some(MicroTime(now)),
                    renew_time: Some(MicroTime(now)),
                    lease_transitions: Some(0),
                    ..Default::default()
                }),
            };
            match api.create(&PostParams::default(), &lease).await {
                Ok(_) => Ok(true),
                Err(kube::Error::Api(ae)) if ae.code == 409 => Ok(false),
                Err(err) => Err(err),
            }
        }
        Some(mut existing) => {
            let expired = is_lease_expired(&existing, now);
            let spec = existing.spec.get_or_insert_with(LeaseSpec::default);
            let current_holder = spec.holder_identity.as_deref();
            if current_holder == Some(identity) {
                spec.renew_time = Some(MicroTime(now));
                spec.lease_duration_seconds = Some(duration_secs);
            } else if expired {
                let transitions = spec.lease_transitions.unwrap_or(0).saturating_add(1);
                spec.holder_identity = Some(identity.to_string());
                spec.lease_duration_seconds = Some(duration_secs);
                spec.acquire_time = Some(MicroTime(now));
                spec.renew_time = Some(MicroTime(now));
                spec.lease_transitions = Some(transitions);
            } else {
                return Ok(false);
            }

            match api
                .replace(&config.lease_name, &PostParams::default(), &existing)
                .await
            {
                Ok(_) => Ok(true),
                Err(kube::Error::Api(ae)) if ae.code == 409 => Ok(false),
                Err(err) => Err(err),
            }
        }
    }
}

/// Blocks until this replica acquires leadership or `shutdown` triggers.
pub async fn wait_until_leader(
    client: &Client,
    namespace: &str,
    config: &LeaderElectionConfig,
    identity: &str,
    shutdown: &CancellationToken,
) -> bool {
    let retry_delay = Duration::from_secs(config.renew_interval_secs.max(2));
    loop {
        if shutdown.is_cancelled() {
            return false;
        }
        match try_acquire_or_renew(client, namespace, config, identity).await {
            Ok(true) => {
                info!(lease = %config.lease_name, %identity, "acquired operator leader lease");
                return true;
            }
            Ok(false) => {}
            Err(err) => {
                warn!(lease = %config.lease_name, error = %err, "leader lease acquisition error");
            }
        }
        tokio::select! {
            () = tokio::time::sleep(retry_delay) => {}
            () = shutdown.cancelled() => return false,
        }
    }
}

/// Renews the leader lease continuously; tolerates transient API errors until the lease
/// duration expires (`renewDeadline`), returning only when leadership is lost or shutdown occurs.
pub async fn renew_leader_loop(
    client: Client,
    namespace: String,
    config: LeaderElectionConfig,
    identity: String,
    shutdown: CancellationToken,
) {
    let interval = Duration::from_secs(config.renew_interval_secs.max(2));
    let deadline =
        Duration::from_secs(u64::try_from(config.lease_duration_secs.max(5)).unwrap_or(30));
    let mut last_renewed = std::time::Instant::now();

    loop {
        let sleep_dur = if last_renewed.elapsed() > interval {
            Duration::from_secs(2)
        } else {
            interval
        };
        tokio::select! {
            () = tokio::time::sleep(sleep_dur) => {}
            () = shutdown.cancelled() => return,
        }
        match try_acquire_or_renew(&client, &namespace, &config, &identity).await {
            Ok(true) => {
                last_renewed = std::time::Instant::now();
            }
            Ok(false) => {
                warn!(lease = %config.lease_name, %identity, "lost operator leader lease");
                return;
            }
            Err(err) => {
                if last_renewed.elapsed() >= deadline {
                    warn!(
                        lease = %config.lease_name,
                        error = %err,
                        "failed to renew leader lease before lease duration expired; stepping down"
                    );
                    return;
                }
                warn!(
                    lease = %config.lease_name,
                    error = %err,
                    "transient error renewing leader lease; retrying"
                );
            }
        }
    }
}
