use metrics::{counter, gauge, histogram};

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
