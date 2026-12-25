# Keto

**Keto** is a 100% Kubernetes-native platform for streaming Linux desktops and single applications into the browser—built on **Selkies 2.x**. Its goal is to provide a clean, uncompromising open-source alternative to Kasm Workspaces, designed to run on Kubernetes clusters without an external database and without ingress-controller lock-in.

---

## Core Principles

- **100% Kubernetes-Native:** All state, templates, quotas, and network profiles live as typed Kubernetes CRDs (`keto.io/v1alpha1`). Out-of-the-box compatibility with GitOps (Flux, ArgoCD) while remaining manageable through the Admin UI.
- **Ingress- & Cluster-Agnostic:** Keto ships its own HTTP/WebSocket stream proxy (`keto-proxy`) and works behind any ingress controller, Gateway API implementation, and **Authentik Proxy Outpost**.
- **Zero-Trust & Defense-in-Depth:** Every session request is secured across four layers—edge/outpost authentication, proxy ownership checks, Kubernetes `NetworkPolicy` isolation, and container hardening including per-session secrets.
- **Uncompromising Kasm-Class Experience:** Ephemeral & persistent workspaces, concurrent sessions, hierarchical quotas, live cold-start progress, multi-monitor support, session sharing (`Viewer` & `Controller`), an admin console, and generic GPU scheduling.
- **Unified Design (`KronosUI`):** The SvelteKit frontend uses the component system and design tokens of [`Aelytud/KronosUI`](https://github.com/Aelytud/KronosUI) (`@aelytud/kronos-ui`).

---

## Tech Stack

| Layer | Technology |
|---|---|
| **Backend & Operator** | Rust (`axum`, `kube-rs`, `tokio-tungstenite`, `tower`) |
| **Frontend** | SvelteKit 2 + Svelte 5 + TypeScript (`@aelytud/kronos-ui`, static SPA) |
| **Streaming** | Selkies 2.x (`pixelflux` / `pcmflux`, WebSocket-first, optional WebRTC/TURN) |
| **Deployment & Config** | Kubernetes CRDs (`keto.io/v1alpha1`), Helm Chart, YAML / GitOps |

---

## Architecture

One binary, `keto`, with the roles `serve` (control-plane API), `operator` (reconciler) and
`proxy` (authenticating stream proxy). They share the Kronos platform crates for HTTP, auth
(Authentik OIDC, Authentik proxy outpost, local accounts), config and telemetry. Details in
[docs/architecture.md](docs/architecture.md).

```text
crates/keto-core      config, CRD types (keto.io/v1alpha1)
crates/keto-operator  kube-rs reconciler
crates/keto-server    /api/v1
crates/keto-proxy     HTTP/WebSocket stream proxy
crates/keto-cli       the `keto` binary
web/                  SvelteKit SPA (@aelytud/kronos-ui)
deploy/charts/keto    Helm chart
examples/             keto*.yaml + example CRDs
```

## Quick start

```bash
cargo run --bin keto -- crds | kubectl apply --server-side -f -
cargo run --bin keto -- all --config examples/keto.dev.yaml
(cd web && npm install && npm run dev)   # http://localhost:5173
```

See [docs/development.md](docs/development.md).

## Configuration

One file, `keto.yaml` (snake_case, JSON Schema in [docs/keto.schema.json](docs/keto.schema.json)),
secrets via `KETO_<SECTION>__<KEY>` environment variables. See [docs/configuration.md](docs/configuration.md).

## Deployment

Helm chart `oci://ghcr.io/aelytud/charts/keto`; images `ghcr.io/aelytud/keto` and
`ghcr.io/aelytud/keto-web`. See [docs/deployment.md](docs/deployment.md).

## Documentation

- [Architecture](docs/architecture.md) – components, CRD data model, security layers, Selkies integration
- [Configuration](docs/configuration.md) – `keto.yaml`, secrets, migration from the old format
- [Deployment](docs/deployment.md) – Helm, Authentik (OIDC / proxy outpost), sessions
- [Development](docs/development.md) – local cluster, checks
- [CRD Reference](docs/crd-reference.md) – `keto.io/v1alpha1`
- [Design history](docs/design/) – original concept and implementation plan

## License

[PolyForm Noncommercial 1.0.0](LICENSE): free to use, not for commercial purposes
