# Keto – Custom Resource Reference (`keto.io/v1alpha1`)

All Keto state lives in four namespaced Kubernetes Custom Resource Definitions under group `keto.io`, version `v1alpha1`.
Generate the exact OpenAPI schemas anytime with:

```bash
cargo run --bin keto -- crds
```

---

## 1. `WorkspaceTemplate` (`wst`)

Defines a launchable containerized desktop or single application.

| Field | Type | Default | Description |
|---|---|---|---|
| `spec.displayName` | `string` | *required* | Human-readable title shown in catalog & HUD |
| `spec.description` | `string` | – | Short catalog description |
| `spec.category` | `string` | `"General"` | Catalog filter category (e.g. `Desktop`, `Browser`, `GPU`) |
| `spec.icon` | `string` | – | Icon identifier (e.g. `mdi:desktop-classic`, `lucide:terminal`) |
| `spec.tags` | `string[]` | `[]` | Searchable catalog tags |
| `spec.sortOrder` | `int32` | `0` | Ascending catalog sort priority |
| `spec.container.image` | `string` | *required* | Selkies 2.x container image |
| `spec.container.imagePullPolicy` | `string` | `"IfNotPresent"` | Kubernetes pull policy |
| `spec.container.shmSize` | `string` | `"1Gi"` | Memory-backed `emptyDir` mounted at `/dev/shm` |
| `spec.container.security.allowPrivilegeEscalation` | `bool` | `false` | Pod container privilege escalation policy |
| `spec.container.security.addCapabilities` | `string[]` | `[]` | Explicit safe capability allowlist (`ALL`/`SYS_ADMIN`/`NET_ADMIN` are always stripped) |
| `spec.selkies.port` | `uint16` | `3000` | Internal HTTP/WS port targeted by `keto-proxy` |
| `spec.selkies.tokenMode` | `bool` | `false` | Enables `SELKIES_MASTER_TOKEN` + `POST /api/tokens` role enforcement |
| `spec.selkies.webrtcEnabled` | `bool` | `false` | Enables WebRTC/TURN injection when cluster `webrtc.enabled` is true |
| `spec.selkies.defaultCodec` | `string` | `"h264"` | Default Selkies video codec (`h264`, `vp8`, `vp9`) |
| `spec.selkies.multiMonitor` | `bool` | `true` | Shows secondary display pop-out (`#display2-right`) in HUD |
| `spec.persistence.mode` | `"ephemeral" \| "persistent"` | `"ephemeral"` | Disposable session vs durable PVC |
| `spec.persistence.storageClassName` | `string` | – | Optional Kubernetes `StorageClass` |
| `spec.persistence.size` | `string` | `"10Gi"` | PVC request size |
| `spec.persistence.mountPath` | `string` | `"/config"` | Container mount path |
| `spec.persistence.allowUserReset` | `bool` | `false` | Allows owner to wipe/recreate PVC from UI |
| `spec.resources.requests` / `limits` | `{cpu, memory}` | *required* | Compute requests & limits |
| `spec.resources.gpu` | `{resourceName, count}` | – | Generic extended resource (`nvidia.com/gpu`, `gpu.intel.com/i915`, `amd.com/gpu`) |
| `spec.resources.nodeSelector` / `tolerations` | map / list | `{}` / `[]` | Pod scheduling constraints |
| `spec.resources.runtimeClassName` | `string` | – | `RuntimeClass` of the Pod, e.g. `nvidia` |
| `spec.volumes` | `[{claimName, mountPath, readOnly}]` | `[]` | Existing PVCs of the workspaces namespace mounted next to the home; `readOnly` defaults to `true` |
| `spec.choices` | `[{id, name, group, description}]` | `[]` | What people pick from on the start page before the start, e.g. the version of a game. The app gets the `id` in `KETO_CHOICE`; the last pick is kept in `spec.choice` of the workspace |
| `spec.podAnnotations` | map | `{}` | Annotations of the workspace Pod, e.g. `k8s.v1.cni.cncf.io/networks` for Multus. `networkPolicyRef` does not cover networks added this way |
| `spec.prepull` | `bool` | `false` | Adds image to `keto-image-prepuller` DaemonSet |
| `spec.lifecycle.idleTimeout` | `string` | `"30m"` | Duration with `0` active connections before auto-stop |
| `spec.lifecycle.idleWarningBefore` | `string` | `"5m"` | Countdown threshold for HUD warning banner |
| `spec.lifecycle.maxDuration` | `string` | `"12h"` | Maximum total runtime before forced stop |
| `spec.lifecycle.startupTimeout` | `string` | `"3m"` | Maximum time allowed to reach `Ready` |
| `spec.lifecycle.allowMultipleInstances` | `bool` | `false` | Allows multiple concurrent instances of this template per user |
| `spec.access.allowedGroups` / `allowedUsers` | `string[]` | `[]` | Access allowlist (empty both = available to all signed-in users) |
| `spec.access.guestInvites` | `bool` | `false` | Everyone who may use the template may invite guests without an account (`GuestInvite`) |
| `spec.networkPolicyRef` | `string` | – | Referenced `WorkspaceNetworkPolicy` name |

---

## 2. `Workspace` (`ws`)

Represents a concrete workspace instance belonging to an owner (`status` subresource tracks runtime state).

- **`spec.templateRef`**: Referenced `WorkspaceTemplate` name.
- **`spec.owner.{uid, username}`**: Immutable owner identity enforced by `keto-proxy` and `keto-server`.
- **`spec.desiredState`**: `Running` or `Stopped`.
- **`spec.ephemeral`** / **`spec.pvcName`**: Storage binding; PVCs are preserved when persistent workspaces stop.
- **`spec.shares[]`**: Active time-limited `Viewer` or `Controller` share grants (`id`, `role`, `createdBy`, `createdAt`, `expiresAt`, `allowedUsers`).
- **`spec.guest`**: Set for a guest without an account (`invite`, `expiresAt`). The workspace is always ephemeral and is deleted when the invitation ends.
- **`status.phase`**: `Pending` → `PullingImage` → `Starting` → `Ready` → `Stopping` → `Stopped` / `Failed`.
- **`status.activeConnections`**, **`status.lastActivityAt`**, **`status.idleShutdownAt`**, **`status.recentEvents`**.

---

## 3. `WorkspaceQuota` (`wsq`)

Enforces user/group/default session and resource limits with precedence **`User` > `Group` > `Default`**:

- **`spec.scope.{type, subject}`**: `Default`, `Group`, or `User`.
- **`spec.limits`**: `maxConcurrentWorkspaces`, `maxPersistentWorkspaces`, `maxTotalCpu`, `maxTotalMemory`, `maxTotalGpu`, `maxTotalStorage`.

---

## 4. `WorkspaceNetworkPolicy` (`wsnp`)

Defines reusable egress isolation profiles translated by `keto-operator` into Kubernetes `NetworkPolicy` objects (ingress is always strictly locked to `keto-proxy`):

- **`spec.mode`**: `InternetOnly` | `CustomEgress` | `Airgapped`.
- **`spec.allowDns`**: Allows UDP/TCP port 53 to `kube-system` (always ignored in `Airgapped`).
- **`spec.blockedCidrs[]`**: IPv4/IPv6 CIDR blocks excluded from `0.0.0.0/0` / `::/0`.
- **`spec.allowedEgress[]`**: Explicit `{ cidr, ports: [{ protocol, port }] }` allowances in `CustomEgress` mode.

---

## `GuestInvite` (`kgi`)

An invitation link (`<public_url>/invite/<name>`) to one template for people without an account.
Created in the portal by anyone who may use a template with `spec.access.guestInvites: true`.
The name is the secret of the link, so reading these objects means being able to join.

- **`spec.createdBy`**, **`spec.host`**, **`spec.groups`**: who invites. The link dies when they lose the template.
- **`spec.templateRef`**, **`spec.choice`**: what the guests run; without `choice` each guest picks a version.
- **`spec.maxGuests`**: guests playing at the same time (1 to 7).
- **`spec.createdAt`**, **`spec.expiresAt`**: at most 90 days ahead.

A guest sees only this template, always gets an ephemeral workspace, and cannot share, open shares
of others, create tokens or list people. Deleting the invitation in the portal also deletes the
workspaces of its guests.
