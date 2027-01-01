use std::collections::BTreeSet;
use std::io::BufRead as _;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use anyhow::Context as _;
use clap::{Parser, Subcommand};
use keto_core::{Config, build_rbac_service};
use keto_operator::run_operator;
use keto_proxy::{
    ActivityTracker, KubeActivityReporter, KubeWorkspaceCache, ProxyState, run_proxy,
};
use keto_server::{
    ApiTokenStore, GuestAwareResolver, InviteStore, KetoTokenVerifier, KubeApiTokenStore,
    KubeControlPlaneStore, KubeInviteStore, KubePreferencesStore, KubeRbacStore,
    KubeTemplateAccessStore, SelkiesTokenClient, ServerState,
};
use kronos_auth::{Auth, PermissionResolver, Principal, Standing};
use kronos_config::{AppConfig as _, Source};
use kronos_http::{CancellationToken, Server};
use kronos_rbac::RbacService;
use kronos_telemetry::MetricsHandle;

#[derive(Debug, Parser)]
#[command(
    name = "keto",
    version,
    about = "Keto: Kubernetes-native Selkies workspace platform"
)]
struct Cli {
    /// Path to `keto.yaml` (default: `./keto.yaml` if present).
    #[arg(long, short, env = "KETO_CONFIG", global = true)]
    config: Option<PathBuf>,

    #[command(subcommand)]
    command: Commands,
}

#[derive(Debug, Subcommand)]
enum Commands {
    /// Run the control-plane API (`/api/v1`).
    Serve,
    /// Run the workspace operator (controllers + leader election).
    Operator,
    /// Run the authenticating HTTP/WebSocket stream proxy.
    Proxy,
    /// Run API, operator and proxy in one process (development, small clusters).
    All,
    /// Print or write the CRD manifests (`keto.io/v1alpha1`).
    Crds {
        /// Output directory (one file per CRD); stdout when omitted.
        #[arg(long, short)]
        output: Option<PathBuf>,
    },
    /// Load and validate the configuration (including environment overrides).
    ValidateConfig,
    /// Print or write the JSON Schema of `keto.yaml`.
    Schema {
        #[arg(long, short)]
        output: Option<PathBuf>,
    },
    /// Print or write the `OpenAPI` 3.1 specification of the HTTP API.
    Openapi {
        #[arg(long, short)]
        output: Option<PathBuf>,
    },
    /// Read a password from stdin and print its argon2id hash for `auth.local.users`.
    HashPassword,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Role {
    Api,
    Operator,
    Proxy,
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let cli = Cli::parse();
    let source = Source {
        path: cli.config.clone(),
    };

    let roles: &[Role] = match cli.command {
        Commands::Crds { output } => return write_crds(output),
        Commands::Schema { output } => {
            kronos_config::write_schema::<Config>(output.as_deref())?;
            return Ok(());
        }
        Commands::Openapi { output } => {
            let doc = serde_json::to_string_pretty(&keto_server::openapi::document(None))?;
            if let Some(path) = output {
                std::fs::write(&path, format!("{doc}\n"))
                    .with_context(|| format!("failed to write {}", path.display()))?;
            } else {
                println!("{doc}");
            }
            return Ok(());
        }
        Commands::HashPassword => {
            let mut line = String::new();
            std::io::stdin().lock().read_line(&mut line)?;
            let password = line.trim_end_matches(['\r', '\n']);
            anyhow::ensure!(!password.is_empty(), "empty password");
            println!("{}", kronos_auth::hash_password(password)?);
            return Ok(());
        }
        Commands::ValidateConfig => {
            kronos_config::load::<Config>(&source)?;
            println!("configuration is valid");
            return Ok(());
        }
        Commands::Serve => &[Role::Api],
        Commands::Operator => &[Role::Operator],
        Commands::Proxy => &[Role::Proxy],
        Commands::All => &[Role::Api, Role::Operator, Role::Proxy],
    };
    run(source, roles).await
}

/// The proxy decides by owner and share and needs no permissions, only whether someone may still
/// use Keto.
struct StandingOnly(RbacService);

#[async_trait::async_trait]
impl PermissionResolver for StandingOnly {
    async fn standing(&self, principal: &Principal, signed_in_at: Option<i64>) -> Standing {
        self.0.standing(principal, signed_in_at).await
    }

    async fn resolve_permissions(&self, _: &Principal) -> anyhow::Result<BTreeSet<String>> {
        Ok(BTreeSet::new())
    }
}

async fn run(source: Source, roles: &[Role]) -> anyhow::Result<()> {
    let cfg: Arc<Config> = Arc::new(kronos_config::load(&source)?);
    kronos_telemetry::init_tracing(Config::APP, &cfg.telemetry)?;
    let metrics: MetricsHandle = kronos_telemetry::init_metrics()?;
    let shutdown = kronos_http::shutdown_token();

    let kube = kube::Client::try_default()
        .await
        .context("failed to initialize the Kubernetes client")?;
    let rbac = build_rbac_service(
        Arc::new(KubeRbacStore::new(
            kube.clone(),
            &cfg.kubernetes.system_namespace,
        )),
        &cfg,
    );
    if roles.contains(&Role::Api) {
        rbac.ensure_defaults()
            .await
            .context("failed to initialize RBAC AccessGroup CRDs")?;
    }
    let invites: Arc<dyn InviteStore> = Arc::new(KubeInviteStore::new(
        kube.clone(),
        &cfg.kubernetes.system_namespace,
    ));
    let token_store: Option<Arc<dyn ApiTokenStore>> =
        if roles.iter().any(|r| matches!(r, Role::Api | Role::Proxy)) {
            Some(Arc::new(KubeApiTokenStore::new(
                kube.clone(),
                &cfg.kubernetes.system_namespace,
                roles.contains(&Role::Api),
            )))
        } else {
            None
        };
    let auth = if let Some(ref store) = token_store {
        let mut builder = Auth::builder(cfg.auth.clone(), &cfg.server)
            .api_tokens(Arc::new(KetoTokenVerifier::new(Arc::clone(store))));
        builder = if roles.contains(&Role::Api) {
            builder.permission_resolver(Arc::new(GuestAwareResolver::new(
                rbac.clone(),
                Arc::clone(&invites),
            )))
        } else {
            builder.permission_resolver(Arc::new(StandingOnly(rbac.clone())))
        };
        Some(
            builder
                .build()
                .context("failed to initialize authentication")?,
        )
    } else {
        None
    };

    let server = Server::new(cfg.server.clone()).with_metrics(metrics);
    let mut tasks = tokio::task::JoinSet::new();

    if roles.contains(&Role::Operator) {
        let (kube, cfg, shutdown) = (kube.clone(), Arc::clone(&cfg), shutdown.clone());
        tasks.spawn(async move { run_operator(kube, cfg, shutdown).await.context("operator") });
    }
    if roles.contains(&Role::Proxy) {
        let ns = &cfg.kubernetes;
        let cache = Arc::new(KubeWorkspaceCache::spawn(
            kube.clone(),
            ns.system_namespace.clone(),
            ns.workspaces_namespace.clone(),
        ));
        let cache_ready = Arc::new(AtomicBool::new(false));
        {
            let cache = Arc::clone(&cache);
            let cache_ready = Arc::clone(&cache_ready);
            tokio::spawn(async move {
                cache.wait_until_ready().await;
                cache_ready.store(true, Ordering::Release);
            });
        }
        server.health().add_check("proxy-cache", move || {
            let cache_ready = Arc::clone(&cache_ready);
            async move {
                if cache_ready.load(Ordering::Acquire) {
                    Ok(())
                } else {
                    Err("workspace reflector cache syncing".to_string())
                }
            }
        });
        let reporter = Arc::new(KubeActivityReporter::new(
            kube.clone(),
            &ns.system_namespace,
        ));
        let state = ProxyState::new(
            Arc::clone(&cfg),
            auth.clone().context("auth")?,
            cache,
            ActivityTracker::new(),
        )?;
        let shutdown = shutdown.clone();
        tasks.spawn(async move { run_proxy(state, reporter, shutdown).await.context("proxy") });
    }

    // The admin listener (health, metrics) runs once per process; with the API it shares
    // `Server::serve`, otherwise it is served alone.
    if roles.contains(&Role::Api) {
        let ns = &cfg.kubernetes;
        let store = Arc::new(KubeControlPlaneStore::spawn(
            kube.clone(),
            ns.system_namespace.clone(),
            ns.workspaces_namespace.clone(),
        ));
        let preferences = Arc::new(KubePreferencesStore::new(
            kube.clone(),
            &ns.system_namespace,
        ));
        let template_access = Arc::new(KubeTemplateAccessStore::new(
            kube,
            ns.system_namespace.clone(),
        ));
        let auth = auth.context("auth")?;
        let state = ServerState::new(
            Arc::clone(&cfg),
            store,
            SelkiesTokenClient::new(),
            rbac,
            token_store.context("token store")?,
            template_access,
            preferences,
        )
        .with_guests(invites, auth.clone());
        let api = auth.install(keto_server::router(state));
        let shutdown = shutdown.clone();
        tasks.spawn(async move { server.serve(api, shutdown).await.context("api") });
    } else {
        let shutdown = shutdown.clone();
        tasks.spawn(async move { server.serve_admin(shutdown).await.context("admin") });
    }

    supervise(tasks, &shutdown).await
}

/// Waits for all roles. If one fails or stops on its own, the others are shut down too.
async fn supervise(
    mut tasks: tokio::task::JoinSet<anyhow::Result<()>>,
    shutdown: &CancellationToken,
) -> anyhow::Result<()> {
    let mut result = Ok(());
    while let Some(joined) = tasks.join_next().await {
        let outcome = joined.context("task panicked").and_then(|r| r);
        if !shutdown.is_cancelled() {
            tracing::error!(error = ?outcome.as_ref().err(), "a role stopped unexpectedly; shutting down");
            shutdown.cancel();
        }
        if result.is_ok() {
            result = outcome;
        }
    }
    result
}

fn write_crds(output: Option<PathBuf>) -> anyhow::Result<()> {
    let Some(dir) = output else {
        print!("{}", keto_core::render_crds_yaml()?);
        return Ok(());
    };
    std::fs::create_dir_all(&dir).with_context(|| format!("failed to create {}", dir.display()))?;
    for (filename, content) in keto_core::render_crd_files()? {
        let path = dir.join(&filename);
        std::fs::write(&path, content)
            .with_context(|| format!("failed to write {}", path.display()))?;
    }
    Ok(())
}
