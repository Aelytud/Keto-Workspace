#![allow(clippy::unwrap_used)]

use keto_core::{Config, StreamRoutingMode};
use kronos_config::{ConfigError, load_str};

fn errors(yaml: &str) -> Vec<String> {
    match load_str::<Config>(yaml) {
        Err(ConfigError::Invalid(errs)) => errs,
        other => panic!("expected validation errors, got {other:?}"),
    }
}

fn example(name: &str) -> String {
    std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples")
            .join(name),
    )
    .unwrap()
    .replace("\r\n", "\n")
}

#[test]
fn examples_are_valid() {
    let secret = "session:\n    secret: \"0123456789abcdef0123456789abcdef\"\n  ";
    let prod = example("keto.yaml").replace("session:\n    ", secret);
    let cfg = load_str::<Config>(&prod).unwrap();
    assert_eq!(cfg.streams.routing_mode, StreamRoutingMode::Subdomain);
    assert!(cfg.operator.leader_election.enabled);

    load_str::<Config>(&example("keto.forward-auth.yaml")).unwrap();
    load_str::<Config>(&example("keto.dev.yaml")).unwrap();
}

#[test]
fn subdomain_streams_with_sessions_need_a_cookie_domain() {
    let errs = errors(
        r#"
server: { public_url: "https://keto.example.com" }
auth:
  session: { secret: "0123456789abcdef0123456789abcdef" }
  oidc: { enabled: true, issuer_url: "https://auth.example.com/o/keto/", client_id: keto }
"#,
    );
    assert!(
        errs.iter().any(|e| e.starts_with("streams.routing_mode")),
        "{errs:?}"
    );
}

#[test]
fn path_routing_needs_proxy_url_and_distinct_ports() {
    let errs = errors(
        r"
auth: { dev: { enabled: true } }
streams: { routing_mode: path }
proxy: { bind: 0.0.0.0:8080 }
",
    );
    assert!(
        errs.iter()
            .any(|e| e.starts_with("streams.proxy_public_url")),
        "{errs:?}"
    );
    assert!(errs.iter().any(|e| e.starts_with("proxy.bind")), "{errs:?}");
}

#[test]
fn stream_urls() {
    let mut cfg = Config::default();
    cfg.streams.base_domain = "ws.example.com".into();
    assert_eq!(
        cfg.streams
            .stream_url("ws-a", Some("shr-1"), Some("tok"), false),
        "https://ws-a.ws.example.com/?share=shr-1#token=tok"
    );
    cfg.streams.routing_mode = StreamRoutingMode::Path;
    cfg.streams.proxy_public_url = Some("https://keto.example.com/".parse().unwrap());
    assert_eq!(
        cfg.streams.stream_url("ws-a", None, None, true),
        "https://keto.example.com/s/ws-a/#shared"
    );
}

#[test]
fn legacy_camel_case_is_rejected() {
    assert!(matches!(
        load_str::<Config>("logLevel: debug\n"),
        Err(ConfigError::Parse(_))
    ));
}
