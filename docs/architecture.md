# Architecture

Platform concerns (HTTP stack, auth, config loading, telemetry, error format) come from the
shared Kronos crates; see
[KronosUI/docs/platform](https://github.com/Aelytud/KronosUI/tree/main/docs/platform).
This document specifies the technical system architecture, the Kubernetes data model (`keto.io/v1alpha1`), the 4-layer security model, and the integration of **Selkies 2.x** and **Authentik**.

---

## 1. System Overview

```mermaid
flowchart TB
    Browser["Browser (User / Viewer)"]
    Edge["Ingress / Gateway API / Authentik Proxy Outpost"]

    subgraph K8s_Sys["Namespace: keto-system"]
        Web["keto-web (SvelteKit SPA / Kronos UI)"]
        Server["keto-server (Rust / Axum REST + SSE)"]
        Proxy["keto-proxy (Rust / HTTP + WS Stream Proxy)"]
        Op["keto-operator (Rust / kube-rs Controller)"]
        API["Kubernetes API Server (CRDs keto.io/v1alpha1)"]
    end

    subgraph K8s_WS["Namespace: keto-workspaces (isolated)"]
        Pod1["Workspace Pod A (Selkies 2.x Port 3000)"]
        PVC1["PVC (persistent only)"]
        Pod2["Workspace Pod B (Ephemeral)"]
    end

    Browser --> Edge
    Edge -->|"UI"| Web
    Edge -->|"API / SSE"| Server
    Edge -->|"Stream (*.ws.domain or /s/id)"| Proxy

    Server <-->|"Watch & Mutate CRDs"| API
    Proxy <-->|"In-Memory CRD Cache + Activity"| API
    Op <-->|"Reconcile Loop"| API

    Proxy -->|"Auth-verified WS/HTTP Stream + Session Token"| Pod1
    Proxy -->|"Auth-verified WS/HTTP Stream"| Pod2
    Op -->|"Creates/Manages Pod, PVC, Service, NetPol, Secret"| Pod1
    Op -->|"Creates/Manages Pod, Service, NetPol, Secret"| Pod2
    Pod1 --- PVC1
```

### Namespace Separation

- **`keto-system`:** Hosts the control plane (`keto-web`, `keto-server`, `keto-proxy`, `keto-operator`). Only these components interact with the Kubernetes API.
- **`keto-workspaces`:** Hosts only dynamically provisioned workspace Pods, their Services, PVCs, per-session Secrets, and NetworkPolicies. Strictly isolated using Pod Security Standards and NetworkPolicies.

---

## 2. Components & Binary Design

All Rust backend logic resides in a single Cargo workspace (`crates/`) and compiles into **one multi-subcommand binary (`keto`)** (`keto serve | operator | proxy | all | crds | validate-config | schema | hash-password`).

Benefits of this design:
- **One admin listener per process:** every role serves `/healthz`, `/readyz` and `/metrics` on `server.admin_bind` (`:9090`).
- **Simple Releases:** One unified container image covers all backend roles (`keto-all-in-one` for local development or small setups, or separate Deployments in the production Helm chart).
- **Least-Privilege RBAC:** In the Helm chart, each role runs under its own `ServiceAccount` with minimal permissions:

| Component | Role | Kubernetes RBAC Permissions |
|---|---|---|
| **`keto-operator`** | `kube-rs` reconcile controller for `Workspace`, `WorkspaceTemplate`, and `WorkspaceNetworkPolicy`; manages Pods, PVCs, Services, Secrets, NetworkPolicies, idle shutdown, max-duration limits, prepull DaemonSet, and garbage collection via `ownerReferences`. | Full access to `keto.io/v1alpha1` (including `status`/finalizers) as well as `pods`, `persistentvolumeclaims`, `services`, `secrets`, `events`, and `networkpolicies` in `keto-workspaces`. |
| **`keto-server`** | Axum REST API (`/api/v1`) + real-time SSE events for `keto-web`; enforces RBAC, group permissions, and `WorkspaceQuota`; mutates `Workspace` CRDs (start, stop, PVC reset, share grants, admin actions). Hosts the Kronos auth endpoints (`/api/v1/auth/*`). | Read/Write on `Workspace` CRDs; Read (plus admin Write) on `WorkspaceTemplate`, `WorkspaceQuota`, `WorkspaceNetworkPolicy`; Read on Nodes/Pods/Events for capacity visibility. |
| **`keto-proxy`** | High-performance HTTP/WebSocket reverse proxy to workspace Pods (port `3000`); maintains an in-memory watch cache of active `Workspace` CRDs and Secrets; verifies ownership or valid share grants on *every* HTTP request and WebSocket upgrade; injects per-session credentials; reports active connections & `lastActivityAt`. | Read-only watch on `Workspace` CRDs, `Services`, and session `Secrets`; update strictly limited to `workspaces/status` (or activity subresource/annotation). No Pod creation privileges. |
| **`keto-web`** | SvelteKit static SPA on `@aelytud/kronos-ui` (catalog, boot overlay, Keto Stream HUD, admin console), served by nginx on `:8080`. | No Kubernetes API permissions (communicates exclusively with `keto-server`). |

---

## 3. Kubernetes Data Model (`keto.io/v1alpha1`)

All CRDs are defined in Rust using `kube-rs` (`CustomResource` derive). Running `keto crds` deterministically generates the CRD YAML manifests for the Helm chart.

### 3.1 `WorkspaceTemplate`

Defines a launchable app or desktop template, including container settings, persistence, resources, lifecycle, and access controls.

```yaml
apiVersion: keto.io/v1alpha1
kind: WorkspaceTemplate
metadata:
  name: debian-desktop
  namespace: keto-system
spec:
  displayName: "Debian Desktop"
  description: "Full Linux workstation (XFCE/Labwc) streamed via Selkies 2.x"
  category: "Desktop"
  icon: "mdi:desktop-classic"
  tags: ["linux", "debian", "office"]
  sortOrder: 10

  container:
    image: "ghcr.io/linuxserver/webtop:debiantrixie"
    imagePullPolicy: IfNotPresent
    shmSize: "1Gi" # mounted as a memory-backed emptyDir at /dev/shm
    env:
      - name: PUID
        value: "1000"
      - name: PGID
        value: "1000"
      - name: TZ
        value: "UTC"

  selkies:
    port: 3000 # internal HTTP port behind keto-proxy
    tokenMode: false # true for images with SELKIES_MASTER_TOKEN (/api/tokens)
    webrtcEnabled: false
    defaultCodec: "h264"

  persistence:
    mode: persistent # ephemeral | persistent
    storageClassName: "longhorn-fast"
    size: "20Gi"
    mountPath: "/config"
    allowUserReset: true

  resources:
    requests:
      cpu: "500m"
      memory: "1Gi"
    limits:
      cpu: "4"
      memory: "8Gi"
    # Optional for GPU workspaces (generic extended resources):
    # gpu:
    #   resourceName: "nvidia.com/gpu"
    #   count: 1
    # nodeSelector:
    #   accelerator: "nvidia-gpu"
    # tolerations: []

  prepull: true

  lifecycle:
    idleTimeout: "30m"
    idleWarningBefore: "5m"
    maxDuration: "12h"
    startupTimeout: "3m"

  access:
    allowedGroups: ["workspace-users", "admins"]
    allowedUsers: []

  networkPolicyRef: "internet-only"
```

### 3.2 `Workspace`

Represents a concrete workspace instance belonging to a user. Live state is stored entirely in the `status` subresource.

```yaml
apiVersion: keto.io/v1alpha1
kind: Workspace
metadata:
  name: ws-alice-debian-desktop-a1b2
  namespace: keto-system
  labels:
    keto.io/owner: "alice"
    keto.io/template: "debian-desktop"
spec:
  templateRef: "debian-desktop"
  owner:
    uid: "8f3c2d10-..."
    username: "alice"
  desiredState: Running # Running | Stopped
  ephemeral: false
  pvcName: "pvc-alice-debian-desktop"
  shares:
    - id: "shr-9x8k2"
      role: Viewer # Viewer | Controller
      createdBy: "alice"
      expiresAt: "2026-12-03T18:00:00Z"
status:
  phase: Ready # Pending | PullingImage | Starting | Ready | Stopping | Stopped | Failed
  podName: "ws-alice-debian-desktop-a1b2"
  serviceName: "ws-alice-debian-desktop-a1b2"
  nodeName: "k8s-worker-02"
  activeConnections: 1
  lastActivityAt: "2026-12-03T15:52:10Z"
  idleShutdownAt: "2026-12-03T16:22:10Z"
  startedAt: "2026-12-03T15:40:02Z"
  conditions:
    - type: Ready
      status: "True"
      reason: "SelkiesHealthy"
      message: "Selkies endpoint reachable on port 3000"
  recentEvents:
    - timestamp: "2026-12-03T15:40:05Z"
      reason: "Scheduled"
      message: "Successfully assigned keto-workspaces/ws-alice-debian-desktop-a1b2 to k8s-worker-02"
```

### 3.3 `WorkspaceQuota`

Defines session and resource limits per scope. When multiple quotas match, the most specific scope takes precedence: **`User` > `Group` > `Default`**.

```yaml
apiVersion: keto.io/v1alpha1
kind: WorkspaceQuota
metadata:
  name: default-users
  namespace: keto-system
spec:
  scope:
    type: Group # Default | Group | User
    subject: "workspace-users"
  limits:
    maxConcurrentWorkspaces: 3
    maxPersistentWorkspaces: 2
    maxTotalCpu: "8"
    maxTotalMemory: "16Gi"
    maxTotalGpu: 1
    maxTotalStorage: "60Gi"
```

### 3.4 `WorkspaceNetworkPolicy`

Reusable egress profiles automatically translated by `keto-operator` into Kubernetes `NetworkPolicy` objects for each workspace Pod (ingress is always strictly limited to `keto-proxy`).

```yaml
apiVersion: keto.io/v1alpha1
kind: WorkspaceNetworkPolicy
metadata:
  name: internet-only
  namespace: keto-system
spec:
  mode: InternetOnly # InternetOnly | CustomEgress | Airgapped
  allowDns: true
  blockedCidrs:
    - "10.0.0.0/8"
    - "172.16.0.0/12"
    - "192.168.0.0/16"
    - "100.64.0.0/10"
    - "169.254.169.254/32" # Cloud metadata protection
    - "fd00::/8"
    - "fe80::/10"
```

Additional standard profiles:
- **`homelab-lan` (`CustomEgress`):** Allows explicitly defined internal CIDR blocks/ports (e.g., NAS or Git servers) alongside internet access.
- **`airgapped` (`Airgapped`):** Blocks all outbound traffic (including DNS), allowing only inbound streaming via `keto-proxy`.

---

## 4. Authentication, Routing & 4-Layer Security Model

### 4.1 Authentication (`kronos-auth`)

`keto-server` and `keto-proxy` use the shared Kronos auth crate and the same `Principal`
(`subject`, `username`, `email`, `groups`, `roles`; admin = role `admin` via `auth.roles`).
Resolution order: session cookie → bearer API token → forward-auth headers → dev.

1. **Authentik proxy outpost (forward auth):** identity headers are accepted **only** from
   `auth.forward_auth.trusted_proxies` (plus an optional constant-time shared secret); any other
   peer is rejected (fail closed).
2. **Native OIDC:** Authorization Code + PKCE against Authentik (or any OIDC provider), stateless
   AES-256-GCM session cookie. For subdomain streams the cookie needs `auth.session.cookie_domain`
   (parent domain) so `<id>.ws.<domain>` receives it; config validation enforces this.
3. **Local accounts:** argon2id users in `auth.local.users` (`keto hash-password`).

The proxy calls `Auth::authenticate` per request and WebSocket upgrade, then strips every
identity header, `Authorization` and all Kronos session cookies before forwarding to the
workspace (it injects the per-session upstream credentials instead).

### 4.2 Routing Modes in `keto-proxy`

1. **Subdomain Mode (Default & Recommended):**
   - URL pattern: `https://<workspace-id>.ws.<domain>/`
   - Enforces true **browser same-origin isolation** between different workspaces as well as between workspaces and the control-plane portal (`https://keto.<domain>/`). Cookies, LocalStorage, ServiceWorkers, and browser permissions (clipboard/microphone) stay isolated per session.
2. **Path Mode (Fallback Without Wildcard DNS/TLS):**
   - URL pattern: `https://<keto-domain>/s/<workspace-id>/`
   - Simplifies deployments where wildcard certificates are not available.

### 4.3 The 4 Security Layers of Every Session

| Layer | Mechanism | Purpose |
|---|---|---|
| **1. Edge / Outpost** | Authentik Proxy Outpost or native OIDC | Prevents any unauthenticated access to UI, API, and stream endpoints. |
| **2. Proxy Authorization** | `keto-proxy` ownership & share verification on *every* HTTP request and WebSocket handshake | Prevents session hijacking: an authenticated User B can never open Session A unless a valid, unexpired share grant exists for User B. |
| **3. Network Isolation** | Kubernetes `NetworkPolicy` in namespace `keto-workspaces` | Workspace Pods accept ingress **exclusively** from Pods labeled `app.kubernetes.io/component: proxy` in `keto-system`. No Pod-to-Pod traffic between workspaces; egress strictly follows `WorkspaceNetworkPolicy`. |
| **4. Container Hardening & Session Secret** | `automountServiceAccountToken: false`, `privileged: false`, dropped capabilities, per-session secret | Prevents Kubernetes API access from inside a workspace. Additionally, the operator injects a random per-session secret (`SELKIES_MASTER_TOKEN` / Basic Auth) known only to `keto-proxy`. |

---

## 5. Selkies 2.x Integration & Streaming Lifecycle

### 5.1 Transport & Container Integration

- **Internal HTTP, External WSS:** Inside the cluster, `keto-proxy` communicates with the workspace Pod over HTTP on **port `3000`** (the unencrypted reverse-proxy port in `baseimage-selkies` intended for upstream proxies; TLS termination happens centrally at the edge/ingress).
- **Selkies 2.x Engine:** Video (`pixelflux` with Wayland/`labwc` or XLibre/DRI3), audio/microphone (`pcmflux` / Opus), clipboard sync, file transfer, and dynamic display resizing run natively over the WebSocket connection.
- **WebRTC / TURN (Optional):** Configurable via `selkies.webrtcEnabled: true` on templates and optional `coturn` settings in the Helm chart if UDP transport is required for specialized scenarios.

### 5.2 Role-Based Session Sharing

- **Token Mode (`selkies.tokenMode: true`):** The operator starts the container with a generated `SELKIES_MASTER_TOKEN`. When a share link is opened, `keto-proxy` or `keto-server` requests a short-lived Selkies token via `POST /api/tokens` with the matching role (`controller` or server-enforced read-only `viewer`).
- **Standard LSIO Fallback:** For images without token mode, `keto-proxy` routes viewer sessions with `#shared` and enforces role restrictions at the proxy.

### 5.3 Multi-Monitor & Idle Detection

- **Multi-Monitor:** The Keto Stream HUD provides a pop-out action for secondary displays using Selkies URL fragments (`#display2-right`).
- **Accurate Idle Detection:** Because all HTTP and WebSocket traffic flows through `keto-proxy`, the proxy tracks active stream WebSockets per workspace in memory and periodically (debounced) updates `status.activeConnections` and `status.lastActivityAt` on the `Workspace` CRD.
- **Idle Flow:**
  1. Once `activeConnections == 0` persists past a threshold, `keto-operator` computes `idleShutdownAt`.
  2. Before expiry (e.g., `idleWarningBefore: 5m`), the HUD displays a warning banner with a countdown and an **"Extend"** action.
  3. After expiry, `keto-operator` stops the workspace (`phase: Stopped`), removing Pod, Service, NetworkPolicy, and session Secret—cleaning up `Workspace` completely when `ephemeral: true`, or preserving the PVC when `persistent`.

---

## 6. Deployment & Repository Layout

### Distribution

- **Container Images:** multi-arch (`linux/amd64`, `linux/arm64`) `keto` (all backend roles,
  default command `serve`) and `keto-web` (nginx SPA).
- **Helm Chart (`deploy/charts/keto/`):** CRDs (`crds/`, generated by `keto crds`), namespaces,
  least-privilege RBAC per role, the default-deny NetworkPolicy for `keto-workspaces`,
  Deployments `operator`, `server`, `proxy`, `web`, optional coturn, `ServiceMonitor`s on the
  admin port, Ingress or Gateway API. See [deployment.md](deployment.md).

### Directory Tree

```text
Keto-Workspace/
├── crates/
│   ├── keto-core/       # Config, CRD types (keto.io/v1alpha1), quantities, constants
│   ├── keto-operator/   # kube-rs reconciler, leader election, prepuller, idle GC
│   ├── keto-server/     # /api/v1 control-plane API, SSE, quotas, sharing, admin
│   ├── keto-proxy/      # authenticating HTTP/WebSocket stream proxy, activity tracker
│   └── keto-cli/        # the `keto` binary (serve | operator | proxy | all | crds | …)
├── web/                 # SvelteKit SPA (@aelytud/kronos-ui)
├── deploy/charts/keto/  # Helm chart
├── examples/            # keto*.yaml configs + example CRDs (templates, quotas, network policies)
└── docs/                # architecture, configuration, deployment, development, crd-reference, design/
```
