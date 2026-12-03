use std::net::SocketAddr;

use axum::extract::State;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::routing::get;
use axum::{Json, Router};
use metrics::{counter, gauge, histogram};
use metrics_exporter_prometheus::{PrometheusBuilder, PrometheusHandle};
use tokio::sync::watch;
use tracing::info;

/// Installs a global Prometheus recorder if none is installed yet and returns its handle.
pub fn init_prometheus_recorder() -> anyhow::Result<PrometheusHandle> {
    let handle = PrometheusBuilder::new().install_recorder()?;
    Ok(handle)
}

pub fn record_reconcile(kind: &'static str) {
    counter!("keto_operator_reconciles_total", "resource" => kind).increment(1);
}

pub fn record_reconcile_error(kind: &'static str) {
    counter!("keto_operator_reconcile_errors_total", "resource" => kind).increment(1);
}

pub fn record_cold_start_seconds(template: &str, secs: f64) {
    histogram!("keto_workspace_cold_start_seconds", "template" => template.to_string())
        .record(secs.max(0.0));
}

pub fn set_active_workspaces_count(count: usize) {
    gauge!("keto_workspaces_active").set(count as f64);
}

/// Runs the operator HTTP server exposing `/healthz`, `/readyz`, and `/metrics`.
pub async fn serve_metrics(
    bind_addr: &str,
    handle: PrometheusHandle,
    mut shutdown: watch::Receiver<bool>,
) -> anyhow::Result<()> {
    let addr: SocketAddr = bind_addr.parse()?;
    let app = Router::new()
        .route(
            "/healthz",
            get(|| async { (StatusCode::OK, Json(serde_json::json!({ "status": "ok" }))) }),
        )
        .route(
            "/readyz",
            get(|| async {
                (
                    StatusCode::OK,
                    Json(serde_json::json!({ "status": "ready" })),
                )
            }),
        )
        .route(
            "/metrics",
            get(|State(h): State<PrometheusHandle>| async move { h.render().into_response() }),
        )
        .with_state(handle);

    let listener = tokio::net::TcpListener::bind(addr).await?;
    info!(%addr, "keto-operator metrics server listening");
    axum::serve(listener, app)
        .with_graceful_shutdown(async move {
            while !*shutdown.borrow() {
                if shutdown.changed().await.is_err() {
                    break;
                }
            }
        })
        .await?;
    Ok(())
}
