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

## Planned Repository Layout

```text
Keto/
├── crates/
│   ├── keto-crds/        # Typed CRDs (keto.io/v1alpha1) + YAML/Schema generator
│   ├── keto-auth/        # Pluggable auth: Trusted Proxy (Authentik Outpost) + Native OIDC
│   ├── keto-operator/    # kube-rs controller (Pods, PVCs, Services, NetPols, Idle-GC, Prepull)
│   ├── keto-server/      # Axum control-plane API, SSE, RBAC, Quotas, Sharing
│   ├── keto-proxy/       # HTTP/WebSocket auth proxy, activity tracking, metrics
│   └── keto-cli/         # Unified binary (operator | server | proxy | all | crds)
├── web/                  # SvelteKit 2 + TypeScript frontend (@aelytud/kronos-ui, static SPA)
├── deploy/
│   └── charts/keto/      # Official Helm chart (CRDs, RBAC, NetworkPolicies, Ingress/Gateway)
├── examples/             # Example templates (Webtop, Browser, IDE, GPU Desktop)
└── docs/                 # Concept, architecture & implementation plan
```

---

## Roadmap (Milestones)

- **M0 – Foundation & Repo Setup:** Cargo workspace, CRD types & schema generator, Helm chart and Nuxt/TS skeletons, local dev environment (`kind`/`k3s`) + CI.
- **M1 – Core Engine:** `keto-operator` (ephemeral & persistent Pods/PVCs, NetworkPolicies, per-session secrets), `keto-proxy` (subdomain & path routing, ownership checks, idle tracking), `keto-auth` (Authentik Outpost + native OIDC).
- **M2 – Full User Experience:** Workspace catalog, My Workspaces, SSE live boot overlay, Keto Stream HUD, PVC reset, concurrent sessions, idle warning & session extension.
- **M3 – Quotas, Sharing & Admin:** `WorkspaceQuota` & `WorkspaceNetworkPolicy`, session sharing (`Viewer`/`Controller`), admin dashboard (live sessions, cluster/GPU capacity, CRD editor with GitOps detection), Prometheus metrics.
- **M4 – Advanced & Release Readiness:** Image prepulling (`prepull: true`), multi-monitor support, generic GPU support (NVIDIA/Intel/AMD), optional WebRTC/TURN, full documentation & OCI Helm chart release.

---

## Documentation

- [Product & Domain Concept](docs/concept.md) – Vision, scope boundaries, feature set, UX, and milestones
- [Technical Architecture](docs/architecture.md) – Components, CRD data model (`keto.io/v1alpha1`), 4-layer security, Selkies 2.x integration, and deployment
- [Implementation Plan](docs/plan.md) – Detailed work packages, dependencies, and acceptance criteria for M0–M4
- [Local Development Guide](docs/local-dev.md) – Running Keto locally with `kind`/`k3s`, `keto all`, and SvelteKit frontend
- [Authentik Proxy Outpost Setup](docs/authentik-setup.md) – Wildcard TLS, ForwardAuth, and trusted CIDR configuration
- [Native OIDC Setup](docs/oidc-setup.md) – Direct Authorization Code + PKCE integration for Authentik, Keycloak, and PocketID
- [CRD Reference](docs/crd-reference.md) – Complete specification for `keto.io/v1alpha1` custom resources
