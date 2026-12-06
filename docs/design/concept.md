# Keto – Product & Domain Concept

> **Historical design document.** Written before the Kronos platform migration: `keto-crds`/`keto-auth`
> are now `keto-core`/`kronos-auth`, and the frontend is SvelteKit, not Nuxt. Current state:
> [architecture.md](../architecture.md).

## 1. Vision & Scope

**Keto** is a standalone, uncompromising open-source alternative to **Kasm Workspaces**, built from the ground up to be **100% Kubernetes-native** on top of **Selkies 2.x**.

Users authenticate via their existing identity provider (primarily **Authentik** via an **Authentik Proxy Outpost** or directly via **OIDC**), pick an authorized template in the web portal (such as a full Linux desktop, an isolated browser, or a development environment), and receive their own containerized workspace in the browser within seconds—either **ephemeral** (disposable session leaving no trace) or **persistent** (backed by a dedicated Kubernetes PVC).

Keto is intentionally designed not as a collection of ad-hoc cluster scripts, but as a cleanly structured, portable Kubernetes product with its own operator, control-plane API, authenticating streaming proxy, Helm chart, and typed Custom Resource Definitions (CRDs).

### Scope Boundaries (What Keto Intentionally Excludes)

To keep the core clean, maintainable, and universally applicable, Keto explicitly draws boundaries around the following areas:

- **No clientless RDP/SSH gateway to existing hosts:** Accessing pre-existing Windows or Linux machines (e.g., via `guacd` / Guacamole) is outside Keto's scope. Keto exclusively orchestrates and streams its own container workspaces inside the cluster.
- **No full VM orchestration:** Workspaces are hardened Linux containers inside Kubernetes (no KubeVirt/Proxmox VM management in the core).
- **No gaming/matchmaking platform in the core:** Dedicated tournament, lobby, or game-launcher orchestration (e.g., for LAN/online multiplayer titles) does not belong in Keto and will be built as a separate platform if needed. However, Keto natively supports **generic GPU scheduling** (e.g., `nvidia.com/gpu`, `gpu.intel.com/i915`, AMD GPUs) via standard Kubernetes resources.

---

## 2. Core Principles

1. **100% Kubernetes-Native (No External Database):**
   All templates, running and stopped workspaces, quotas, and network profiles are stored as typed Kubernetes CRDs (`keto.io/v1alpha1`). This eliminates operating a separate database (no Postgres backups, no schema-migration drift), makes all state inspectable via `kubectl`, and enables GitOps workflows (Flux, ArgoCD) out of the box.
2. **Ingress- & Cluster-Agnostic:**
   No hard coupling to Traefik `IngressRoute`, NGINX annotations, or a specific CNI. Keto ships its own HTTP/WebSocket reverse proxy (`keto-proxy`) and operates cleanly behind any ingress controller, Gateway API implementation, or Authentik Proxy Outpost.
3. **Zero-Trust & Defense-in-Depth:**
   No workspace Pod may ever be reachable directly from the network or by other users. Every HTTP and WebSocket connection is secured at the edge (Outpost/OIDC), in `keto-proxy` (ownership & share-token verification), at the network layer (`NetworkPolicy`), and at the container layer (per-session secret, hardened Pod without a `ServiceAccount` token).
4. **No Compromises on Feature Scope:**
   Designed cleanly and completely rather than taking shortcuts. Ephemeral & persistent sessions, concurrent workspaces, quotas, live boot progress, multi-monitor support, session sharing, an admin console, and observability are first-class parts of the product.
5. **Unified Design System (`Kronos`):**
   The frontend (`web/` built with Nuxt + TypeScript) adopts the design concept and component architecture of [`Aelytud/KronosUI`](https://github.com/Aelytud/KronosUI) as its template so all platform apps share a consistent look and feel.

---

## 3. Complete Feature Set

### 3.1 Workspace Catalog

- Clean overview of all templates (`WorkspaceTemplate`) accessible to the signed-in user, filtered by Authentik groups or OIDC claims.
- **Categories, Search & Tags** (e.g., *Desktop*, *Browser*, *Development*, *GPU*), custom icons, and descriptions.
- **Transparent Metadata per Template:**
  - Persistence mode (*Ephemeral* vs. *Persistent* including storage size)
  - Resource profile (CPU, RAM, GPU)
  - **Live Availability:** For GPU templates or specific `nodeSelector` constraints, Keto inspects live cluster state and clearly indicates in the UI whether capacity is available, all GPU slots are occupied, or matching nodes are currently offline.

### 3.2 Ephemeral vs. Persistent Workspaces

- **Ephemeral (Disposable Session):**
  - Ideal for isolated browsing, one-off testing, or untrusted documents.
  - Runs without a PVC (using only ephemeral Pod storage or a memory-backed `emptyDir`).
  - Upon termination or idle timeout, the Pod, Service, NetworkPolicy, and Secret are deleted without a trace.
- **Persistent (Durable Workspace):**
  - Uses a user- and template-specific Kubernetes PVC (`ws-<user>-<template>`) that persists across Pod stops and is reattached on the next launch.
  - **Self-Service Reset:** When enabled on the template (`allowUserReset: true`), users can reset their persistent workspace directly from the UI (cleanly recreating/wiping the PVC after an explicit confirmation prompt).

### 3.3 Concurrent Sessions & Hierarchical Quotas

- Users can run multiple workspaces concurrently (e.g., `desktop` + `browser`), and optionally multiple instances of the same template (configurable).
- Limits are enforced via `WorkspaceQuota` CRDs with a clear precedence hierarchy (**User > Group > Default**):
  - Maximum concurrent workspaces (`maxConcurrentWorkspaces`)
  - Maximum persistent workspaces (`maxPersistentWorkspaces`)
  - Maximum total CPU, total RAM, GPUs, and PVC storage
- Users can view their current quota usage directly in the UI.

### 3.4 Real-Time Cold-Start Experience & Prepulling

- Instead of a generic loading spinner, `keto-server` streams the exact Pod lifecycle over **Server-Sent Events (SSE)** into a dedicated boot overlay:
  1. `Pending` – Resources and quotas validated; Pod is scheduled onto a node
  2. `PullingImage` – Container image is being pulled (with live Kubernetes event messages)
  3. `Starting` – Container is starting; Selkies health check is running
  4. `Ready` – Seamless transition or embedding of the stream
- **Optional Image Prepulling (`prepull: true`):** For frequently used templates, `keto-operator` maintains a lightweight DaemonSet prepuller so images are already cached on nodes, reducing cold starts to a few seconds.

### 3.5 Keto Stream HUD (In-Session Experience)

A subtle, collapsible **HUD pill** floats above the fullscreen stream to deliver a complete RDP/Kasm-like browser experience:

- **Fullscreen & Display Controls:** Fullscreen toggle, automatic window resize / HiDPI scaling, keyboard shortcuts.
- **Multi-Monitor:** Support for secondary Selkies displays (`#display2-right`, etc.) as dedicated pop-out windows.
- **Idle Timer & Extend:** Visible countdown prior to automatic idle shutdown (e.g., warning 5 minutes before expiry) with an **"Extend Session"** button that resets the timer immediately.
- **Session Sharing:** Quick access to the share modal for generating and revoking invite links.
- **Lifecycle Actions:** Disconnect (workspace continues running until idle timeout), stop workspace immediately, or reset (for persistent workspaces).

*(Video via `pixelflux`, audio/microphone via `pcmflux`/Opus, clipboard sync, and file upload/download are provided natively by Selkies 2.x.)*

### 3.6 Session Sharing (`Viewer` & `Controller`)

- Owners of a running session can generate time-limited share links for other authenticated users:
  - **`Viewer` (Read-Only):** Ideal for support, demos, or pair reviews. Mouse and keyboard input is blocked server-side inside the container via **Selkies Token Mode** (`POST /api/tokens`), with a `#shared` fallback for standard LSIO images.
  - **`Controller` (Co-Control):** Collaborative control over the same desktop.
- Every share grant is recorded in the `Workspace` CRD with its role, expiration (`expiresAt`), and creator, and can be revoked individually at any time.

### 3.7 Admin Console

Users with admin privileges have access to a full management console in `keto-web`:

- **Live Sessions:** Overview of all active and stopped workspaces across all users—including active connection counts, uptime, Pod phase, Kubernetes events, and **Force-Stop**.
- **Cluster & GPU Capacity:** Live utilization of CPU, RAM, storage, and GPU nodes at a glance.
- **Visual CRD Editor + YAML View:**
  - `WorkspaceTemplate`, `WorkspaceQuota`, and `WorkspaceNetworkPolicy` can be created and edited via structured forms or directly as YAML.
  - **GitOps Detection:** CRDs managed by Flux or ArgoCD (detected via standard labels/annotations such as `kustomize.toolkit.fluxcd.io/*` or `argocd.argoproj.io/*`) are automatically marked **GitOps-managed** and protected from accidental UI overwrites.

### 3.8 Generic GPU Support

- Templates declare GPU requirements through standard Kubernetes extended resources (`nvidia.com/gpu`, `gpu.intel.com/i915`, `amd.com/gpu`) alongside optional `nodeSelector` and `tolerations`.
- No vendor-specific broker hacks: this generic resource model works seamlessly with 1:1 PCI passthrough as well as cluster-level NVIDIA time-slicing or MIG.

### 3.9 Observability & Optional Extensions

- **Prometheus `/metrics`:** Exports metrics for active workspaces, cold-start duration histograms, active WebSocket connections, proxy throughput, quota rejections, and GPU allocation.
- **Structured Logging:** JSON logs across all Rust components (`tracing`).
- **WebRTC / TURN (Optional):** By default, Keto uses WebSocket/WSS through `keto-proxy` (requiring no extra exposed ports or TURN infrastructure). For latency-sensitive scenarios, WebRTC and a `coturn` endpoint can be enabled optionally in templates and the Helm chart.

---

## 4. Tech Stack & Kronos Integration

| Layer | Choice | Rationale |
|---|---|---|
| **Backend & K8s Operator** | **Rust** (`axum`, `kube-rs`, `tokio-tungstenite`, `tower`) | Memory-safe, minimal footprint, first-class Kubernetes operator framework (`kube-rs`), and high-performance async WebSocket proxying. |
| **Frontend** | **Nuxt + TypeScript** (`web/`) | Type-safe SSR/SPA framework adopting the design concept and component structure of [`Aelytud/KronosUI`](https://github.com/Aelytud/KronosUI). |
| **Streaming Engine** | **Selkies 2.x** (`pixelflux`, `pcmflux`) | Modern browser-native streaming protocol (WebSockets + WebCodecs/Opus) with broad container support from LinuxServer.io and official Selkies images. |
| **Configuration & Deployment** | **YAML** (CRDs `keto.io/v1alpha1`, Helm Chart) | Standardized Kubernetes packaging for Flux, ArgoCD, and `helm install`. |

---

## 5. Implementation Milestones

| Milestone | Focus | Key Deliverables |
|---|---|---|
| **M0 – Foundation & Repo Setup** | Structure & Tooling | Rust Cargo workspace, CRD types + schema generator (`keto-crds`), Helm chart skeleton, Nuxt/TS frontend skeleton following `Kronos`, local dev environment (`kind`/`k3s`) & CI. |
| **M1 – Core Engine** | Operator, Proxy & Auth | `keto-operator` (ephemeral/persistent Pods & PVCs, NetworkPolicies, per-session secrets, Pod hardening), `keto-proxy` (subdomain & path routing, ownership checks, idle tracking), `keto-auth` (Authentik Proxy Outpost + native OIDC). |
| **M2 – Full User Experience** | End-to-End Workspace UX | Workspace catalog, My Workspaces, SSE live boot overlay, Keto Stream HUD, PVC reset, concurrent sessions, idle warning & session extension. |
| **M3 – Quotas, Sharing & Admin** | Governance & Operations | `WorkspaceQuota` & `WorkspaceNetworkPolicy`, session sharing (`Viewer`/`Controller` via Selkies Token Mode), admin dashboard including CRD editor with GitOps detection, Prometheus metrics. |
| **M4 – Advanced & Release Readiness** | Performance & Delivery | Image prepulling (`prepull: true`), multi-monitor (`#display2-right`), generic GPU support with live node availability, optional WebRTC/TURN, complete docs & OCI Helm chart release. |
