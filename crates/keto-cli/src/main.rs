mod config;
mod telemetry;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use anyhow::Context;
use clap::{Parser, Subcommand};
use keto_auth::Authenticator;
use keto_operator::{init_prometheus_recorder, run_operator};
use keto_proxy::{
    ActivityTracker, KubeActivityReporter, KubeWorkspaceCache, ProxyState, run_proxy,
};
use keto_server::{KubeControlPlaneStore, SelkiesTokenClient, ServerState, run_server};
use kube::Client;
use tokio::sync::watch;
use tracing::info;

use crate::config::KetoConfig;
use crate::telemetry::init_tracing;

#[derive(Debug, Parser)]
#[command(
    name = "keto",
    version,
    about = "Keto – 100% Kubernetes-native Selkies 2.x workspace platform"
)]
struct Cli {
    /// Optional path to a YAML configuration file.
    #[arg(long, env = "KETO_CONFIG", global = true)]
    config: Option<PathBuf>,

    #[command(subcommand)]
    command: Commands,
}

#[derive(Debug, Subcommand)]
enum Commands {
    /// Generate Kubernetes CRD YAML manifests (`keto.io/v1alpha1`).
    Crds {
        /// Optional output directory; if omitted, prints multi-document YAML to stdout.
        #[arg(long, short)]
        output: Option<PathBuf>,
    },
    /// Run the Kubernetes workspace operator (`keto-operator`).
    Operator,
    /// Run the control-plane REST + SSE API server (`keto-server`).
    Server,
    /// Run the authenticating HTTP/WebSocket stream proxy (`keto-proxy`).
    Proxy,
    /// Run operator, server, and proxy concurrently in one process (dev / small clusters).
    All,
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let cli = Cli::parse();
    let cfg = KetoConfig::load(cli.config.as_deref())?;

    if let Commands::Crds { output } = cli.command {
        return run_crds(output);
    }

    init_tracing(cfg.log_format, &cfg.log_level);

    let metrics_handle =
        init_prometheus_recorder().context("failed to install Prometheus metrics recorder")?;
    let kube_client = Client::try_default()
        .await
        .context("failed to initialize Kubernetes client")?;

    let (shutdown_tx, shutdown_rx) = watch::channel(false);
    tokio::spawn(wait_for_shutdown_signal(shutdown_tx));

    let upkeep_handle = metrics_handle.clone();
    let mut upkeep_rx = shutdown_rx.clone();
    tokio::spawn(async move {
        let mut ticker = tokio::time::interval(Duration::from_secs(10));
        loop {
            tokio::select! {
                _ = ticker.tick() => {
                    upkeep_handle.run_upkeep();
                }
                res = upkeep_rx.changed() => {
                    if res.is_err() || *upkeep_rx.borrow() {
                        break;
                    }
                }
            }
        }
    });

    match cli.command {
        Commands::Crds { .. } => unreachable!(),
        Commands::Operator => {
            run_operator(kube_client, cfg.operator, Some(metrics_handle), shutdown_rx).await?;
        }
        Commands::Server => {
            let auth = Authenticator::from_config(&cfg.server.auth)?;
            let store = Arc::new(KubeControlPlaneStore::spawn(
                kube_client,
                cfg.system_namespace.clone(),
                cfg.workspaces_namespace.clone(),
            ));
            let state = ServerState::new(
                cfg.server,
                auth,
                store,
                SelkiesTokenClient::new(),
                Some(metrics_handle),
            );
            run_server(state, shutdown_rx).await?;
        }
        Commands::Proxy => {
            let auth = Authenticator::from_config(&cfg.proxy.auth)?;
            let cache = Arc::new(KubeWorkspaceCache::spawn(
                kube_client.clone(),
                cfg.system_namespace.clone(),
                cfg.workspaces_namespace.clone(),
            ));
            let reporter = Arc::new(KubeActivityReporter::new(
                kube_client,
                &cfg.system_namespace,
            ));
            let state = ProxyState::new(cfg.proxy, auth, cache, ActivityTracker::new())?;
            run_proxy(state, reporter, Some(metrics_handle), shutdown_rx).await?;
        }
        Commands::All => {
            let op_client = kube_client.clone();
            let srv_client = kube_client.clone();
            let prx_client = kube_client;

            let op_cfg = cfg.operator.clone();
            let srv_cfg = cfg.server.clone();
            let prx_cfg = cfg.proxy.clone();

            let srv_auth = Authenticator::from_config(&srv_cfg.auth)?;
            let prx_auth = Authenticator::from_config(&prx_cfg.auth)?;

            let srv_store = Arc::new(KubeControlPlaneStore::spawn(
                srv_client,
                cfg.system_namespace.clone(),
                cfg.workspaces_namespace.clone(),
            ));
            let prx_cache = Arc::new(KubeWorkspaceCache::spawn(
                prx_client.clone(),
                cfg.system_namespace.clone(),
                cfg.workspaces_namespace.clone(),
            ));
            let prx_reporter =
                Arc::new(KubeActivityReporter::new(prx_client, &cfg.system_namespace));

            let srv_state = ServerState::new(
                srv_cfg,
                srv_auth,
                srv_store,
                SelkiesTokenClient::new(),
                Some(metrics_handle),
            );
            let prx_state = ProxyState::new(prx_cfg, prx_auth, prx_cache, ActivityTracker::new())?;

            let (op_res, srv_res, prx_res) = tokio::join!(
                run_operator(op_client, op_cfg, None, shutdown_rx.clone()),
                run_server(srv_state, shutdown_rx.clone()),
                run_proxy(prx_state, prx_reporter, None, shutdown_rx),
            );
            op_res.context("operator exited unexpectedly")?;
            srv_res.context("server exited unexpectedly")?;
            prx_res.context("proxy exited unexpectedly")?;
        }
    }

    Ok(())
}

async fn wait_for_shutdown_signal(shutdown_tx: watch::Sender<bool>) {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };

    #[cfg(unix)]
    let terminate = async {
        if let Ok(mut sigterm) =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        {
            sigterm.recv().await;
        } else {
            futures_pending().await;
        }
    };

    #[cfg(not(unix))]
    let terminate = futures_pending();

    tokio::select! {
        _ = ctrl_c => {
            info!("received SIGINT; shutting down gracefully");
        }
        _ = terminate => {
            info!("received SIGTERM; shutting down gracefully");
        }
    }
    let _ = shutdown_tx.send(true);
}

async fn futures_pending() {
    std::future::pending::<()>().await;
}

fn run_crds(output: Option<PathBuf>) -> anyhow::Result<()> {
    if let Some(dir) = output {
        std::fs::create_dir_all(&dir)
            .with_context(|| format!("failed to create CRD directory {}", dir.display()))?;
        for (filename, content) in keto_crds::render_crd_files()? {
            let path = dir.join(&filename);
            std::fs::write(&path, content)
                .with_context(|| format!("failed to write {}", path.display()))?;
        }
        return Ok(());
    }

    let yaml = keto_crds::render_crds_yaml()?;
    print!("{yaml}");
    Ok(())
}
