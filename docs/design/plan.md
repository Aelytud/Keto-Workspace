# Keto – Implementation Plan

> **Historical design document.** Written before the Kronos platform migration: `keto-crds`/`keto-auth`
> are now `keto-core`/`kronos-auth`, and the frontend is SvelteKit, not Nuxt. Current state:
> [architecture.md](../architecture.md).

This plan translates the [Product & Domain Concept](concept.md) and [Technical Architecture](architecture.md) into concrete, sequential work packages (**M0–M4**) with clear acceptance criteria (*Definition of Done*).

---

## Milestone Overview

| Milestone | Focus | Dependency |
|---|---|---|
| **M0 – Foundation & Repo Setup** | Rust workspace, CRDs, Helm chart, Nuxt skeleton, CI & local dev environment | – |
| **M1 – Core Engine** | `keto-operator`, `keto-auth`, `keto-proxy` including 4-layer security | M0 |
| **M2 – Full User Experience** | `keto-server` API/SSE, `keto-web` (`Kronos` style), boot overlay & Stream HUD | M1 |
| **M3 – Quotas, Sharing & Admin** | `WorkspaceQuota`, Selkies token sharing, admin console & Prometheus | M2 |
| **M4 – Advanced & Release Readiness** | Prepulling, multi-monitor, GPU availability, optional WebRTC/TURN & releases | M3 |

---

## M0 – Foundation & Repo Setup

**Goal:** Establish a clean project foundation for backend, frontend, Kubernetes CRDs, Helm deployment, and automated quality checks.

### Work Packages

1. **Rust Cargo Workspace (`Cargo.toml`, `crates/`):**
   - Create crates: `keto-crds`, `keto-auth`, `keto-operator`, `keto-server`, `keto-proxy`, `keto-cli`.
   - Unified multi-subcommand CLI (`keto operator | server | proxy | all | crds`) in `keto-cli`.
   - Standardized logging (`tracing` with JSON output) and configuration loading via env/YAML.
2. **CRD Types & Generator (`crates/keto-crds`):**
   - Rust structs using `kube-rs` (`CustomResource` derive) for `WorkspaceTemplate`, `Workspace`, `WorkspaceQuota`, and `WorkspaceNetworkPolicy` under `keto.io/v1alpha1`.
   - `keto crds` subcommand for deterministic export of CRD YAML manifests and OpenAPI schemas.
3. **Frontend Skeleton (`web/`):**
   - Initialize Nuxt + TypeScript with strict typechecking enabled.
   - Prepare layout, theme, and component structure following the [`Aelytud/KronosUI`](https://github.com/Aelytud/KronosUI) template.
4. **Helm Chart & Examples (`deploy/charts/keto/`, `examples/`):**
   - Helm chart skeleton (`keto-system` & `keto-workspaces` namespaces, CRDs, least-privilege RBAC ServiceAccounts, values schema).
   - Example manifests in `examples/` (including `debian-desktop`, `firefox-ephemeral`, `default-quota`, `internet-only`).
5. **Local Dev Environment & CI (`.github/workflows/`):**
   - Local development guide for `kind`/`k3s`.
   - GitHub Actions workflows for `cargo fmt --check`, `cargo clippy -- -D warnings`, `cargo test`, `nuxt typecheck`, and `helm lint`.

### Acceptance Criteria (Definition of Done)

- `keto crds` generates valid Kubernetes CRD YAMLs that apply cleanly to a local `kind`/`k3s` cluster (`kubectl apply -f`).
- `cargo test`, `cargo clippy`, `nuxt typecheck`, and `helm lint` pass cleanly in CI.
- The Helm chart renders cleanly via `helm template`.

---

## M1 – Core Engine (Operator, Proxy & Auth)

**Goal:** End-to-end functional Kubernetes lifecycle and secured streaming at the infrastructure layer (prior to the full frontend).

### Work Packages

1. **`keto-operator` (`crates/keto-operator`):**
   - Reconcile loop for `Workspace`:
     - Provision/reuse PVCs for `persistent` templates (preserving PVCs on stop) vs. Pod-only lifecycle for `ephemeral` templates.
     - Create hardened workspace Pods in `keto-workspaces` (`automountServiceAccountToken: false`, `privileged: false`, dropped capabilities, memory-backed `emptyDir` for `/dev/shm`, configured `resources`/`nodeSelector`/`tolerations`).
     - Generate a random per-session secret (`SELKIES_MASTER_TOKEN` / Basic Auth) for each running Pod.
     - Create ClusterIP Service (port `3000`) and per-workspace `NetworkPolicy` derived from `WorkspaceNetworkPolicy` (ingress strictly from `keto-proxy` Pods).
     - Configure `ownerReferences` for automatic garbage collection and finalizers for ordered teardown.
   - Live status tracking (`phase`: `Pending` → `PullingImage` → `Starting` → `Ready` → `Stopping` → `Stopped` → `Failed`), forwarding Kubernetes events into `status.recentEvents`, and enforcing `idleTimeout` and `maxDuration`.
2. **`keto-auth` (`crates/keto-auth`):**
   - Shared `Principal` model (`uid`, `username`, `email`, `groups`, `is_admin`).
   - **Mode A (Trusted Proxy / Authentik Proxy Outpost):** Extract configurable identity headers (`X-authentik-*`), strictly validated against `trustedProxyCidrs` and an optional shared secret.
   - **Mode B (Native OIDC):** Authorization Code Flow + PKCE against OIDC providers with signed, encrypted `HttpOnly` session cookies carrying group claims.
3. **`keto-proxy` (`crates/keto-proxy`):**
   - In-memory watch cache for `Workspace` CRDs, `Services`, and session `Secrets`.
   - HTTP & WebSocket reverse proxy targeting Pod port `3000` (injecting per-session credentials).
   - **Strict Authorization:** Ownership or valid share check on *every* HTTP request and *every* WebSocket handshake.
   - Support for both routing modes: subdomain (`<workspace-id>.ws.<domain>`) and path (`/s/<workspace-id>/`).
   - In-memory tracking of active stream WebSockets with debounced updates to `activeConnections` and `lastActivityAt`.

### Acceptance Criteria (Definition of Done)

- `Workspace` CRDs applied via `kubectl apply` (both an `ephemeral` and a `persistent` example) automatically start isolated Selkies Pods reachable exclusively via `keto-proxy`.
- Unauthorized users or direct Pod connections from other Pods are reliably blocked (403 at the proxy or dropped by `NetworkPolicy`).
- Upon `idleTimeout` expiry, `keto-operator` automatically stops the Pod; PVCs are preserved for `persistent` workspaces and all resources are removed for `ephemeral` ones.
- Integration tests cover both auth modes and proxy ownership enforcement.

---

## M2 – Full User Experience

**Goal:** Complete user-facing interface in the `Kronos` design system with catalog, real-time boot tracking, and Stream HUD.

### Work Packages

1. **`keto-server` (`crates/keto-server`):**
   - REST API (`/api/v1`) for catalog queries (filtered by user groups), workspace lifecycle (`start`, `stop`, `extend`, `reset-pvc`), user workspaces, and health/readiness endpoints.
   - SSE endpoint (`/api/v1/workspaces/:id/events`) streaming real-time updates for `phase`, `recentEvents`, `activeConnections`, and `idleShutdownAt`.
   - Live node/GPU availability inspection from cluster state for catalog status badges.
2. **`keto-web` (`web/` in the `Kronos` design system):**
   - **Workspace Catalog:** Categories, search, tags, icons, persistence/resource badges, and live availability indicators (*Available*, *Busy*, *Node Offline*).
   - **My Workspaces:** Overview of concurrent active sessions and stopped persistent workspaces.
   - **Real-Time Cold-Start Overlay:** SSE-powered boot progress display showing phases and Kubernetes events until seamless stream launch.
   - **Keto Stream HUD:** Collapsible overlay pill over the fullscreen stream with fullscreen toggle, idle countdown including warning banner (`idleWarningBefore`) and **"Extend Session"** button, disconnect, stop, and **PVC reset** (when `allowUserReset: true`, with confirmation dialog).

### Acceptance Criteria (Definition of Done)

- A user signs in via Authentik Outpost (or native OIDC), sees only authorized templates, launches multiple workspaces concurrently, watches cold-start progress live over SSE, extends an expiring session from the HUD, and can cleanly reset a persistent PVC.
- The UI adheres consistently to the `Kronos` component and design architecture.

---

## M3 – Quotas, Sharing & Admin Console

**Goal:** Complete multi-user governance, role-based session sharing, admin operations view, and observability.

### Work Packages

1. **Hierarchical Quotas (`WorkspaceQuota`):**
   - Precedence evaluation (`User > Group > Default`) in `keto-server` before every workspace launch.
   - Enforcement of `maxConcurrentWorkspaces`, `maxPersistentWorkspaces`, `maxTotalCpu`, `maxTotalMemory`, `maxTotalGpu`, and `maxTotalStorage`.
   - Quota usage visualization in `keto-web` with clear error feedback when limits are exceeded.
2. **Role-Based Session Sharing:**
   - API endpoints & HUD modal to create, list, and revoke share grants (`Viewer` read-only / `Controller` co-control, configurable expiration).
   - Integration with **Selkies Token Mode** (`SELKIES_MASTER_TOKEN` + `POST /api/tokens`) for server-enforced viewer permissions, plus a clean `#shared` fallback for standard LSIO images.
3. **Admin Console (`keto-web` + Admin API):**
   - Live overview of all running and stopped workspaces across all users, including events and **Force-Stop**.
   - Live cluster & GPU capacity view (nodes, CPU, RAM, storage, allocated GPUs).
   - Visual CRD editor + YAML toggle for `WorkspaceTemplate`, `WorkspaceQuota`, and `WorkspaceNetworkPolicy`.
   - **GitOps Detection:** Automatic detection and write-protection for CRDs managed by Flux or ArgoCD (`kustomize.toolkit.fluxcd.io/*`, `argocd.argoproj.io/*`).
4. **Observability:**
   - Prometheus `/metrics` endpoint in `keto-server`, `keto-proxy`, and `keto-operator` (active workspaces, cold-start latency histogram, WebSocket connections, proxy throughput, quota rejections, GPU utilization).
   - Optional `ServiceMonitor` template in the Helm chart.

### Acceptance Criteria (Definition of Done)

- Quota violations are deterministically rejected server-side with clear UI feedback, and rejections are recorded in Prometheus metrics.
- A `Viewer` share link reliably blocks mouse/keyboard input while `Controller` allows co-control; revoked or expired shares lose access immediately.
- Admins can inspect/force-stop live sessions and edit non-GitOps CRDs directly, while GitOps-managed CRDs remain protected.

---

## M4 – Advanced & Release Readiness

**Goal:** Minimal cold-start latency, advanced desktop capabilities, generic GPU operations, and production-ready distribution.

### Work Packages

1. **Image Prepulling (`prepull: true`):**
   - `keto-operator` manages a lightweight prepull DaemonSet (or node-targeted pull Pods) for flagged templates.
2. **Multi-Monitor Support:**
   - HUD action to open secondary displays in dedicated pop-out windows using Selkies fragments (`#display2-right`).
3. **Generic GPU Support:**
   - Support for arbitrary Kubernetes extended resources (`nvidia.com/gpu`, `gpu.intel.com/i915`, `amd.com/gpu`) including `nodeSelector`, `tolerations`, and live display of free/occupied GPU slots in the catalog.
4. **Optional WebRTC / TURN (`coturn`):**
   - Configurable template opt-in (`selkies.webrtcEnabled`) and optional `coturn` integration in the Helm chart.
5. **Documentation & Release Pipeline:**
   - Step-by-step guides for Authentik Proxy Outpost, native OIDC, TLS/wildcard setup, and CRD reference.
   - Automated multi-arch container builds (`linux/amd64`, `linux/arm64`) and publishing of the official Helm chart as an OCI artifact.

### Acceptance Criteria (Definition of Done)

- Templates with `prepull: true` launch without image-pull delays on prepared nodes.
- Multi-monitor pop-outs and GPU workspaces work reproducibly via standard Kubernetes manifests.
- The Helm chart (`deploy/charts/keto/`) and multi-arch images are packaged as a reproducible release with complete documentation.
