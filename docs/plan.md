# Keto – Umsetzungsplan

Dieser Plan überführt das [Produkt- & Fachkonzept](concept.md) und die [Technische Architektur](architecture.md) in konkrete, aufeinander aufbauende Arbeitspakete (**M0–M4**) mit klaren Abnahmekriterien (*Definition of Done*).

---

## Übersicht der Meilensteine

| Meilenstein | Schwerpunkt | Abhängigkeit |
|---|---|---|
| **M0 – Fundament & Repo-Aufbau** | Rust-Workspace, CRDs, Helm-Chart, Nuxt-Gerüst, CI & lokale Dev-Umgebung | – |
| **M1 – Core Engine** | `keto-operator`, `keto-auth`, `keto-proxy` inkl. 4-Schichten-Security | M0 |
| **M2 – Volles User-Erlebnis** | `keto-server` API/SSE, `keto-web` (`Kronos`-Stil), Boot-Overlay & Stream HUD | M1 |
| **M3 – Quotas, Sharing & Admin** | `WorkspaceQuota`, Selkies Token Sharing, Admin-Konsole & Prometheus | M2 |
| **M4 – Advanced & Release-Reife** | Prepulling, Multi-Monitor, GPU-Verfügbarkeit, optionales WebRTC/TURN & Releases | M3 |

---

## M0 – Fundament & Repo-Aufbau

**Ziel:** Saubere Projektbasis für Backend, Frontend, Kubernetes-CRDs, Helm-Deployment und automatisierte Qualitätssicherung.

### Arbeitspakete

1. **Rust Cargo Workspace (`Cargo.toml`, `crates/`):**
   - Anlegen der Crates: `keto-crds`, `keto-auth`, `keto-operator`, `keto-server`, `keto-proxy`, `keto-cli`.
   - Gemeinsames Multi-Subcommand-CLI (`keto operator | server | proxy | all | crds`) in `keto-cli`.
   - Einheitliches Logging-Setup (`tracing` mit JSON-Output) und Konfigurations-Parsing über Env/YAML.
2. **CRD-Typen & Generator (`crates/keto-crds`):**
   - Rust-Structs mit `kube-rs` (`CustomResource`-Derive) für `WorkspaceTemplate`, `Workspace`, `WorkspaceQuota` und `WorkspaceNetworkPolicy` unter `keto.io/v1alpha1`.
   - Subcommand `keto crds` zum deterministischen Exportieren der CRD-YAML-Dateien und OpenAPI-Schemas.
3. **Frontend-Grundgerüst (`web/`):**
   - Initialisierung von Nuxt + TypeScript mit strengen Typecheck-Einstellungen.
   - Vorbereitung der Layout-, Theme- und Komponentenstruktur nach der Schablone [`Aelytud/Kronos`](https://github.com/Aelytud/Kronos).
4. **Helm-Chart & Beispiele (`deploy/charts/keto/`, `examples/`):**
   - Grundgerüst des Helm Charts (Namespaces `keto-system` & `keto-workspaces`, CRDs, RBAC-ServiceAccounts mit Minimalrechten, Values-Struktur).
   - Beispiel-Manifeste in `examples/` (u. a. `debian-desktop`, `firefox-ephemeral`, `default-quota`, `internet-only`).
5. **Lokale Dev-Umgebung & CI (`.github/workflows/`):**
   - Lokaler Dev-Setup-Guide für `kind`/`k3s`.
   - GitHub-Actions-Workflows für `cargo fmt --check`, `cargo clippy -- -D warnings`, `cargo test`, `nuxt typecheck` und `helm lint`.

### Abnahmekriterien (Definition of Done)

- `keto crds` generiert valide Kubernetes-CRD-YAMLs, die sich fehlerfrei in einen lokalen `kind`/`k3s`-Cluster einspielen lassen (`kubectl apply -f`).
- `cargo test`, `cargo clippy`, `nuxt typecheck` und `helm lint` laufen in der CI vollständig grün durch.
- Das Helm Chart lässt sich per `helm template` sauber rendern.

---

## M1 – Core Engine (Operator, Proxy & Auth)

**Ziel:** End-to-End lauffähiger Kubernetes-Lifecycle und abgesichertes Streaming auf Infrastruktur-Ebene (noch ohne vollständiges Frontend).

### Arbeitspakete

1. **`keto-operator` (`crates/keto-operator`):**
   - Reconcile-Loop für `Workspace`:
     - Erzeugen/Wiederverwenden von PVCs bei `persistent` (inkl. Retention-Verhalten bei Stopp) vs. reiner Pod-Nutzung bei `ephemeral`.
     - Erzeugen gehärteter Workspace-Pods in `keto-workspaces` (`automountServiceAccountToken: false`, `privileged: false`, gedroppte Capabilities, Memory-`emptyDir` für `/dev/shm`, konfigurierte `resources`/`nodeSelector`/`tolerations`).
     - Generieren eines zufälligen Per-Session-Secrets (`SELKIES_MASTER_TOKEN` / Basic Auth) pro laufendem Pod.
     - Erzeugen von ClusterIP-Service (Port `3000`) und workspace-spezifischer `NetworkPolicy` auf Basis von `WorkspaceNetworkPolicy` (Ingress ausschließlich von `keto-proxy`-Pods).
     - Saubere `ownerReferences` für automatische Garbage Collection und Finalizer für geordneten Abbau.
   - Live-Statuspflege (`phase`: `Pending` → `PullingImage` → `Starting` → `Ready` → `Stopping` → `Stopped` → `Failed`), Übernahme von K8s-Events in `status.recentEvents` und Durchsetzung von `idleTimeout` sowie `maxDuration`.
2. **`keto-auth` (`crates/keto-auth`):**
   - Gemeinsames `Principal`-Modell (`uid`, `username`, `email`, `groups`, `is_admin`).
   - **Modus A (Trusted Proxy / Authentik Proxy Outpost):** Auslesen konfigurierbarer Identity-Header (`X-authentik-*`), strikt abgesichert über `trustedProxyCidrs` und optionales Shared-Secret.
   - **Modus B (Natives OIDC):** Authorization Code Flow + PKCE gegen OIDC-Provider mit signierten, verschlüsselten `HttpOnly`-Session-Cookies inkl. Gruppen-Claims.
3. **`keto-proxy` (`crates/keto-proxy`):**
   - In-Memory-Watch-Cache auf `Workspace`-CRDs, `Services` und Session-`Secrets`.
   - HTTP- & WebSocket-Reverse-Proxy auf Pod-Port `3000` (inkl. Injektion des Per-Session-Secrets).
   - **Strikte Autorisierung:** Ownership- bzw. gültiger Share-Check bei *jedem* HTTP-Request und *jedem* WebSocket-Handshake.
   - Unterstützung beider Routing-Modi: Subdomain (`<workspace-id>.ws.<domain>`) und Pfad (`/s/<workspace-id>/`).
   - Zählen aktiver Stream-WebSockets im Arbeitsspeicher und gedebounctes Zurückschreiben von `activeConnections` + `lastActivityAt`.

### Abnahmekriterien (Definition of Done)

- Per `kubectl apply` angelegte `Workspace`-CRDs (je ein `ephemeral` und ein `persistent` Beispiel) starten automatisch isolierte Selkies-Pods und sind ausschließlich über `keto-proxy` erreichbar.
- Unbefugte User oder direkte Pod-Zugriffe aus anderen Pods werden zuverlässig blockiert (403 am Proxy bzw. Drop durch `NetworkPolicy`).
- Nach Ablauf des `idleTimeout` stoppt `keto-operator` den Pod automatisch; bei `persistent` bleibt das PVC erhalten, bei `ephemeral` werden alle Ressourcen entfernt.
- Integrations-Tests decken beide Auth-Modi und die Proxy-Ownership-Prüfung ab.

---

## M2 – Volles User-Erlebnis

**Ziel:** Vollständige Benutzer-Oberfläche im `Kronos`-Designsystem mit Katalog, Echtzeit-Boot-Tracking und Stream HUD.

### Arbeitspakete

1. **`keto-server` (`crates/keto-server`):**
   - REST-API (`/api/v1`) für Katalog-Abfrage (gefiltert nach User-Gruppen), Workspace-Lifecycle (`start`, `stop`, `extend`, `reset-pvc`), eigene aktive/gestoppte Workspaces und Health/Readiness.
   - SSE-Endpunkt (`/api/v1/workspaces/:id/events`) für Echtzeit-Updates von `phase`, `recentEvents`, `activeConnections` und `idleShutdownAt`.
   - Live-Prüfung von Node-/GPU-Verfügbarkeit aus dem Cluster-Zustand für Katalog-Badges.
2. **`keto-web` (`web/` im `Kronos`-Designsystem):**
   - **Workspace-Katalog:** Kategorien, Suche, Tags, Icons, Persistenz-/Ressourcen-Badges sowie Live-Verfügbarkeitsstatus (*Verfügbar*, *Ausgelastet*, *Node offline*).
   - **Meine Workspaces:** Parallele aktive Sessions sowie pausierte persistente Workspaces auf einen Blick.
   - **Echtzeit-Kaltstart-Overlay:** SSE-gestützte Live-Statusanzeige mit Fortschrittsphasen und K8s-Events bis zum nahtlosen Öffnen des Streams.
   - **Keto Stream HUD:** Einklappbarer Overlay-Pill über dem Vollbild-Stream mit Vollbild-Toggle, Idle-Countdown inkl. Vorwarn-Banner (`idleWarningBefore`) und **„Session verlängern“**-Button, Disconnect, Stopp sowie **PVC-Reset** (bei `allowUserReset: true`, mit Sicherheitsabfrage).

### Abnahmekriterien (Definition of Done)

- Ein Benutzer meldet sich über Authentik Outpost (oder natives OIDC) an, sieht nur seine freigegebenen Vorlagen, startet mehrere Workspaces parallel, verfolgt den Kaltstart live über SSE, verlängert bei Idle-Warnung im HUD und kann ein persistentes PVC sauber zurücksetzen.
- Die UI folgt konsistent der `Kronos`-Komponenten- und Designstruktur.

---

## M3 – Quotas, Sharing & Admin-Konsole

**Ziel:** Vollständige Multi-User-Governance, rollenbasiertes Session-Sharing, Admin-Betriebsansicht und Observability.

### Arbeitspakete

1. **Hierarchische Quotas (`WorkspaceQuota`):**
   - Auswertungslogik (`User > Group > Default`) in `keto-server` vor jedem Workspace-Start.
   - Berücksichtigung von `maxConcurrentWorkspaces`, `maxPersistentWorkspaces`, `maxTotalCpu`, `maxTotalMemory`, `maxTotalGpu` und `maxTotalStorage`.
   - Quota-Auslastungsanzeige in `keto-web` inkl. verständlicher Fehlermeldungen bei Überschreitung.
2. **Rollenbasiertes Session-Sharing:**
   - API-Endpunkte & HUD-Modal zum Erstellen, Auflisten und Widerrufen von Share-Grants (`Viewer` Read-Only / `Controller` Co-Control, konfigurierbare Ablaufzeit).
   - Integration mit **Selkies Token Mode** (`SELKIES_MASTER_TOKEN` + `POST /api/tokens`) für serverseitig erzwungene Viewer-Rechte sowie sauberem `#shared`-Fallback für Standard-LSIO-Images.
3. **Admin-Konsole (`keto-web` + Admin-API):**
   - Übersicht über alle laufenden und gestoppten Workspaces aller Benutzer inkl. Events und **Force-Stop**.
   - Live-Cluster- & GPU-Kapazitätsansicht (Nodes, CPU, RAM, Storage, belegte GPUs).
   - Visueller CRD-Editor + YAML-Ansicht für `WorkspaceTemplate`, `WorkspaceQuota` und `WorkspaceNetworkPolicy`.
   - **GitOps-Erkennung:** Automatische Markierung und Schreibschutz für CRDs mit Flux-/ArgoCD-Labels/Annotations (`kustomize.toolkit.fluxcd.io/*`, `argocd.argoproj.io/*`).
4. **Observability:**
   - Prometheus-`/metrics`-Endpunkt in `keto-server`, `keto-proxy` und `keto-operator` (aktive Workspaces, Kaltstart-Dauer-Histogramm, WebSocket-Verbindungen, Proxy-Traffic, Quota-Ablehnungen, GPU-Auslastung).
   - Optionales `ServiceMonitor`-Template im Helm Chart.

### Abnahmekriterien (Definition of Done)

- Quota-Verletzungen werden serverseitig deterministisch abgelehnt und in der UI sauber erklärt; Prometheus zählt die Ablehnung.
- Ein `Viewer`-Share-Link verhindert Maus-/Tastatureingaben zuverlässig, während `Controller` Co-Control erlaubt; widerrufene oder abgelaufene Shares verlieren sofort den Zugang.
- Admins können Live-Sessions inspizieren/beenden und nicht-GitOps-CRDs direkt editieren, während GitOps-CRDs geschützt bleiben.

---

## M4 – Advanced & Release-Reife

**Ziel:** Maximale Startgeschwindigkeit, erweiterte Desktop-Funktionen, generischer GPU-Betrieb und produktionsfertige Auslieferung.

### Arbeitspakete

1. **Image-Prepulling (`prepull: true`):**
   - `keto-operator` verwaltet ein leichtgewichtiges Prepull-DaemonSet (bzw. node-spezifische Pull-Pods) für markierte Templates.
2. **Multi-Monitor-Unterstützung:**
   - HUD-Aktion zum Öffnen von Sekundärbildschirmen als eigenes Pop-out-Fenster über Selkies-Fragmente (`#display2-right`).
3. **Generischer GPU-Support:**
   - Unterstützung beliebiger Kubernetes Extended Resources (`nvidia.com/gpu`, `gpu.intel.com/i915`, `amd.com/gpu`) inkl. `nodeSelector`, `tolerations` und Live-Anzeige freier/belegter GPU-Slots im Katalog.
4. **Optionales WebRTC / TURN (`coturn`):**
   - Konfigurierbare Aktivierung im Template (`selkies.webrtcEnabled`) und optionale `coturn`-Integration im Helm Chart.
5. **Dokumentation & Release-Pipeline:**
   - Schritt-für-Schritt-Guides für Authentik Proxy Outpost, natives OIDC, TLS/Wildcard-Setup und CRD-Referenz.
   - Automatisierte Multi-Arch-Container-Builds (`linux/amd64`, `linux/arm64`) und Veröffentlichung des offiziellen Helm Charts als OCI-Artifact.

### Abnahmekriterien (Definition of Done)

- Templates mit `prepull: true` starten ohne Image-Pull-Wartezeit auf vorbereiteten Nodes.
- Multi-Monitor-Popouts und GPU-Workspaces funktionieren reproduzierbar über Standard-Kubernetes-Manifeste.
- Helm Chart (`deploy/charts/keto/`) und Multi-Arch-Images sind als reproduzierbares Release paketiert und vollständig dokumentiert.
