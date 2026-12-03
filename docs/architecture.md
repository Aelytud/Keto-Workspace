# Keto – Technische Architektur

Dieses Dokument beschreibt die technische Systemarchitektur, das Kubernetes-Datenmodell (`keto.io/v1alpha1`), das 4-Schichten-Sicherheitsmodell sowie die Integration von **Selkies 2.x** und **Authentik**.

---

## 1. Systemübersicht

```mermaid
flowchart TB
    Browser["Browser (User / Viewer)"]
    Edge["Ingress / Gateway API / Authentik Proxy Outpost"]

    subgraph K8s_Sys["Namespace: keto-system"]
        Web["keto-web (Nuxt + TS / Kronos)"]
        Server["keto-server (Rust / Axum REST + SSE)"]
        Proxy["keto-proxy (Rust / HTTP + WS Stream Proxy)"]
        Op["keto-operator (Rust / kube-rs Controller)"]
        API["Kubernetes API Server (CRDs keto.io/v1alpha1)"]
    end

    subgraph K8s_WS["Namespace: keto-workspaces (isoliert)"]
        Pod1["Workspace Pod A (Selkies 2.x Port 3000)"]
        PVC1["PVC (nur bei persistent)"]
        Pod2["Workspace Pod B (Ephemeral)"]
    end

    Browser --> Edge
    Edge -->|"UI"| Web
    Edge -->|"API / SSE"| Server
    Edge -->|"Stream (*.ws.domain oder /s/id)"| Proxy

    Server <-->|"Watch & Mutate CRDs"| API
    Proxy <-->|"In-Memory CRD Cache + Activity"| API
    Op <-->|"Reconcile Loop"| API

    Proxy -->|"Auth-geprüfter WS/HTTP Stream + Session-Token"| Pod1
    Proxy -->|"Auth-geprüfter WS/HTTP Stream + Session-Token"| Pod2
    Op -->|"Erstellt/Steuert Pod, PVC, Service, NetPol, Secret"| Pod1
    Op -->|"Erstellt/Steuert Pod, Service, NetPol, Secret"| Pod2
    Pod1 --- PVC1
```

### Namespace-Trennung

- **`keto-system`:** Enthält die Control-Plane (`keto-web`, `keto-server`, `keto-proxy`, `keto-operator`). Nur diese Komponenten sprechen mit der Kubernetes API.
- **`keto-workspaces`:** Enthält ausschließlich die dynamisch erzeugten Workspace-Pods, zugehörige Services, PVCs, Per-Session-Secrets und NetworkPolicies. Strikte Abschottung durch Pod Security Standards und NetworkPolicies.

---

## 2. Komponenten & Binary-Design

Die gesamte Rust-Backend-Logik liegt in einem gemeinsamen Cargo-Workspace (`crates/`) und wird als **ein einziges Multi-Subcommand-Binary (`keto`)** gebaut (`keto operator | server | proxy | all | crds`).

Vorteile dieses Designs:
- **Einfache Releases:** Ein zentrales Container-Image für alle Backend-Rollen (`keto-all-in-one` für lokale Entwicklung / kleine Setups, oder getrennte Deployments im Produktiv-Helm-Chart).
- **Minimales RBAC-Prinzip (Least Privilege):** Im Helm Chart erhält jede Rolle ihren eigenen `ServiceAccount` mit minimalen Rechten:

| Komponente | Rolle | Kubernetes-RBAC-Rechte |
|---|---|---|
| **`keto-operator`** | `kube-rs` Reconcile-Controller für `Workspace`, `WorkspaceTemplate`, `WorkspaceNetworkPolicy`; verwaltet Pods, PVCs, Services, Secrets, NetworkPolicies, Idle-Shutdown, Max-Duration-Limits, Prepull-DaemonSet und Garbage Collection via `ownerReferences`. | Vollzugriff auf `keto.io/v1alpha1` (inkl. `status`/Finalizers) sowie `pods`, `persistentvolumeclaims`, `services`, `secrets`, `events`, `networkpolicies` in `keto-workspaces`. |
| **`keto-server`** | Axum REST-API (`/api/v1`) + SSE-Echtzeit-Events für `keto-web`; prüft RBAC, Gruppenrechte und `WorkspaceQuota`; mutiert `Workspace`-CRDs (Start, Stop, PVC-Reset, Share-Grants, Admin-Aktionen); exportiert `/metrics`. | Read/Write auf `Workspace`-CRDs; Read (plus Admin-Write) auf `WorkspaceTemplate`, `WorkspaceQuota`, `WorkspaceNetworkPolicy`; Read auf Nodes/Pods/Events für Kapazitätsanzeige. |
| **`keto-proxy`** | Performanter HTTP/WebSocket-Reverse-Proxy zu Workspace-Pods (Port `3000`); hält einen In-Memory-Watch-Cache aller aktiven `Workspace`-CRDs + Secrets; prüft bei *jedem* HTTP-Request und WebSocket-Upgrade Besitzrechte oder gültige Share-Grants; injiziert Per-Session-Credentials; meldet aktive Verbindungen & `lastActivityAt` zurück. | Read-Only-Watch auf `Workspace`-CRDs, `Services` und Session-`Secrets`; Update ausschließlich auf `workspaces/status` (bzw. Activity-Annotation/Subresource). Keine Pod-Erstellungsrechte. |
| **`keto-web`** | Nuxt + TypeScript Frontend auf Basis der Komponentenschablone [`Aelytud/Kronos`](https://github.com/Aelytud/Kronos) (Katalog, Boot-Overlay, Keto Stream HUD, Admin-Konsole). | Keine Kubernetes-API-Rechte (kommuniziert ausschließlich mit `keto-server`). |

---

## 3. Kubernetes-Datenmodell (`keto.io/v1alpha1`)

Alle CRDs werden in Rust über `kube-rs` (`CustomResource`-Derive) definiert. Aus den Rust-Typen generiert `keto crds` deterministisch die CRD-YAML-Manifeste für das Helm Chart.

### 3.1 `WorkspaceTemplate`

Definiert eine startbare App- oder Desktop-Vorlage, inklusive Container-Konfiguration, Persistenz, Ressourcen, Lifecycle und Zugriffsrechten.

```yaml
apiVersion: keto.io/v1alpha1
kind: WorkspaceTemplate
metadata:
  name: debian-desktop
  namespace: keto-system
spec:
  displayName: "Debian Desktop"
  description: "Vollständiger Linux-Arbeitsplatz (XFCE/Labwc) über Selkies 2.x"
  category: "Desktop"
  icon: "mdi:desktop-classic"
  tags: ["linux", "debian", "office"]
  sortOrder: 10

  container:
    image: "ghcr.io/linuxserver/webtop:debiantrixie"
    imagePullPolicy: IfNotPresent
    shmSize: "1Gi" # wird als Memory-emptyDir nach /dev/shm gemountet
    env:
      - name: PUID
        value: "1000"
      - name: PGID
        value: "1000"
      - name: TZ
        value: "Europe/Berlin"

  selkies:
    port: 3000 # interner HTTP-Port hinter keto-proxy
    tokenMode: false # true bei Images mit SELKIES_MASTER_TOKEN (/api/tokens)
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
    # Optional für GPU-Workspaces (generische Extended Resources):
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

Repräsentiert eine konkrete Instanz eines Benutzers. Der Live-Zustand liegt vollständig im `status`-Subresource.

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

Definiert Session- und Ressourcen-Limits pro Ebene. Bei mehreren passenden Quotas gilt die spezifischste Ebene: **`User` > `Group` > `Default`**.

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

Wiederverwendbare Egress-Profile, die der `keto-operator` automatisch in Kubernetes-`NetworkPolicy`-Objekte für jeden Workspace-Pod übersetzt (Ingress ist immer strikt auf `keto-proxy` beschränkt).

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
    - "169.254.169.254/32" # Cloud-Metadata-Schutz
    - "fd00::/8"
    - "fe80::/10"
```

Weitere Standardprofile:
- **`homelab-lan` (`CustomEgress`):** Erlaubt gezielt definierte interne CIDR-Blöcke / Ports (z. B. NAS/Git-Server) neben Internetzugang.
- **`airgapped` (`Airgapped`):** Kein ausgehender Traffic (auch kein DNS), nur eingehendes Streaming über `keto-proxy`.

---

## 4. Authentifizierung, Routing & 4-Schichten-Sicherheitsmodell

### 4.1 Pluggable Auth (`keto-auth`)

Sowohl `keto-server` als auch `keto-proxy` nutzen dasselbe `Principal`-Modell (`uid`, `username`, `email`, `groups`, `is_admin`):

1. **Modus A – Trusted Proxy / Authentik Proxy Outpost (primär):**
   - Keto steht hinter dem **Authentik Proxy Outpost** (oder einem kompatiblen Auth-Proxy wie Authelia / `oauth2-proxy`).
   - Unauthentifizierte Requests werden bereits am Edge/Outpost abgefangen und erreichen Keto nicht.
   - `keto-auth` liest konfigurierbare Identity-Header (Standard für Authentik: `X-authentik-username`, `X-authentik-uid`, `X-authentik-groups`, `X-authentik-email`) **ausschließlich dann**, wenn die Quell-IP in den konfigurierten `trustedProxyCidrs` liegt und optional ein Shared-Secret-Header übereinstimmt.
2. **Modus B – Natives OIDC (eingebaut für Cluster ohne Outpost):**
   - Direkte Integration über OpenID Connect (Authorization Code Flow + PKCE) gegen Authentik, Keycloak, PocketID etc.
   - Signierte, verschlüsselte `HttpOnly`-Session-Cookies mit Gruppen-Claims.

### 4.2 Routing-Modi in `keto-proxy`

1. **Subdomain-Modus (Standard & empfohlen):**
   - URL-Schema: `https://<workspace-id>.ws.<domain>/`
   - Bietet echte **Browser-Same-Origin-Isolation** zwischen verschiedenen Workspaces sowie zwischen Workspaces und dem Control-Plane-Portal (`https://keto.<domain>/`). Cookies, LocalStorage, ServiceWorker und Browser-Permissions (Zwischenablage/Mikrofon) bleiben sauber pro Session isoliert.
2. **Pfad-Modus (Fallback ohne Wildcard-DNS/-TLS):**
   - URL-Schema: `https://<keto-domain>/s/<workspace-id>/`
   - Erleichtert schnelle Deployments, falls kein Wildcard-Zertifikat vorhanden ist.

### 4.3 Die 4 Sicherheitsebenen jeder Session

| Ebene | Schutzmechanismus | Zweck |
|---|---|---|
| **1. Edge / Outpost** | Authentik Proxy Outpost oder natives OIDC | Verhindert jeden unauthentifizierten Zugriff auf UI, API und Stream-Endpunkte. |
| **2. Proxy-Autorisierung** | `keto-proxy` Ownership- & Share-Check bei *jedem* HTTP-Request und WebSocket-Handshake | Verhindert Session-Hijacking: Ein eingeloggter User B kann niemals Session A öffnen, sofern kein gültiger, nicht abgelaufener Share-Grant für User B vorliegt. |
| **3. Netzwerk-Isolation** | Kubernetes `NetworkPolicy` im Namespace `keto-workspaces` | Workspace-Pods akzeptieren Ingress **ausschließlich** von Pods mit Label `app.kubernetes.io/component: proxy` in `keto-system`. Kein Pod-zu-Pod-Traffic zwischen Workspaces; Egress streng nach `WorkspaceNetworkPolicy`. |
| **4. Container-Hardening & Session-Secret** | `automountServiceAccountToken: false`, `privileged: false`, abgeworfene Capabilities, Per-Session-Secret | Kein Zugriff auf die Kubernetes API aus einem Workspace heraus. Zusätzlich injiziert der Operator pro laufendem Pod ein zufälliges Per-Session-Secret (`SELKIES_MASTER_TOKEN` / Basic Auth), das nur `keto-proxy` kennt. |

---

## 5. Selkies 2.x Integration & Streaming-Lifecycle

### 5.1 Transport & Container-Anbindung

- **Internes HTTP, externes WSS:** Innerhalb des Clusters spricht `keto-proxy` mit dem Workspace-Pod über HTTP auf **Port `3000`** (bei `baseimage-selkies` der unverschlüsselte Reverse-Proxy-Port für vorgelagerte Proxys; TLS-Terminierung erfolgt zentral am Edge/Ingress).
- **Selkies 2.x Engine:** Video (`pixelflux` mit Wayland/`labwc` oder XLibre/DRI3), Audio/Mikrofon (`pcmflux` / Opus), Zwischenablage, Datei-Transfer und dynamisches Display-Resize laufen nativ über die WebSocket-Verbindung.
- **WebRTC / TURN (optional):** Über `selkies.webrtcEnabled: true` im Template und optionale `coturn`-Konfiguration im Helm Chart zuschaltbar, falls für besondere Szenarien UDP-Transport benötigt wird.

### 5.2 Rollenbasiertes Session-Sharing

- **Token Mode (`selkies.tokenMode: true`):** Der Operator startet den Container mit einem generierten `SELKIES_MASTER_TOKEN`. Beim Öffnen eines Share-Links fordert `keto-proxy` bzw. `keto-server` über `POST /api/tokens` ein kurzlebiges Selkies-Token mit passender Rolle an (`controller` oder serverseitig erzwungenes `viewer` Read-Only).
- **Standard-LSIO-Fallback:** Bei Images ohne Token-Mode leitet `keto-proxy` Viewer-Sessions gezielt mit `#shared` ein und überwacht die Rolle am Proxy.

### 5.3 Multi-Monitor & Idle-Erkennung

- **Multi-Monitor:** Das Keto Stream HUD bietet eine Pop-out-Funktion für Sekundärbildschirme über Selkies-Fragmente (`#display2-right`).
- **Präzise Idle-Erkennung:** Da sämtlicher HTTP- und WebSocket-Traffic durch `keto-proxy` läuft, zählt der Proxy aktive Stream-WebSockets pro Workspace direkt im Arbeitsspeicher und aktualisiert periodisch (gedebounced) `status.activeConnections` und `status.lastActivityAt` auf dem `Workspace`-CRD.
- **Idle-Ablauf:**
  1. Sobald `activeConnections == 0` über einen definierten Schwellwert hinaus bleibt, berechnet `keto-operator` `idleShutdownAt`.
  2. Im HUD erscheint vor Ablauf (z. B. `idleWarningBefore: 5m`) ein Banner mit Countdown und **„Verlängern“**-Aktion.
  3. Nach Ablauf stoppt `keto-operator` den Workspace (`phase: Stopped`), löscht Pod, Service, NetworkPolicy und Session-Secret – bei `ephemeral: true` wird der `Workspace` komplett bereinigt, bei `persistent` bleibt das PVC erhalten.

---

## 6. Deployment & Geplante Repository-Struktur

### Auslieferung

- **Container-Images:** Multi-Arch-Builds (`linux/amd64`, `linux/arm64`) für das `keto`-Backend-Image und das `keto-web`-Image.
- **Helm Chart (`deploy/charts/keto/`):**
  - Installiert CRDs (`keto.io/v1alpha1`), Namespaces (`keto-system`, `keto-workspaces`), RBAC, NetworkPolicies, Deployments (`operator`, `server`, `proxy`, `web`), Services, optionales `ServiceMonitor` (Prometheus) sowie konfigurierbares Ingress / Gateway API (`HTTPRoute`).
  - Lässt sich direkt mit **Flux**, **ArgoCD** oder `helm install` deployen.

### Verzeichnisbaum

```text
Keto/
├── Cargo.toml                  # Rust Workspace-Definition
├── crates/
│   ├── keto-crds/              # CRD-Structs (keto.io/v1alpha1) & Schema-Generator
│   ├── keto-auth/              # Trusted Proxy (Authentik Outpost) & Native OIDC
│   ├── keto-operator/          # kube-rs Reconciler, Prepuller, Idle-GC
│   ├── keto-server/            # Axum Control-Plane API, SSE, Quotas, Sharing
│   ├── keto-proxy/             # HTTP/WebSocket Auth-Proxy & Activity-Tracker
│   └── keto-cli/               # Entrypoint (operator | server | proxy | all | crds)
├── web/                        # Nuxt + TypeScript Frontend (Kronos-Designkonzept)
├── deploy/
│   └── charts/keto/            # Offizielles Helm Chart
├── examples/                   # Beispiel-CRDs (Templates, Quotas, NetworkPolicies)
└── docs/
    ├── concept.md              # Produkt- & Fachkonzept
    ├── architecture.md         # Technische Architektur
    └── plan.md                 # Umsetzungsplan (M0–M4)
```
