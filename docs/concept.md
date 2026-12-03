# Keto – Produkt- & Fachkonzept

## 1. Vision & Einordnung

**Keto** ist eine eigenständige, kompromisslose Open-Source-Alternative zu **Kasm Workspaces**, die von Grund auf **100 % Kubernetes-nativ** auf Basis von **Selkies 2.x** entwickelt wird.

Benutzer melden sich über ihr bestehendes Identity-Management (primär **Authentik** über einen **Authentik Proxy Outpost** oder direkt per **OIDC**) an, wählen im Web-Portal eine freigegebene Vorlage (z. B. einen vollständigen Linux-Desktop, einen isolierten Browser oder eine Entwicklungsumgebung) und erhalten innerhalb weniger Sekunden ihren eigenen Container-Workspace im Browser – wahlweise **ephemeral** (Wegwerf-Session ohne Spuren) oder **persistent** (mit eigenem Kubernetes-PVC).

Keto wird bewusst nicht als Sammlung loser Cluster-Skripte gebaut, sondern als sauber strukturiertes, portables Kubernetes-Produkt mit eigenem Operator, Control-Plane-API, authentifizierendem Streaming-Proxy, Helm Chart und typisierten Custom Resource Definitions (CRDs).

### Abgrenzung (Was Keto bewusst *nicht* ist)

Um den Kern sauber, wartbar und universell einsetzbar zu halten, grenzt sich Keto klar von folgenden Bereichen ab:

- **Kein Clientless-RDP-/SSH-Gateway zu Bestandsgeräten:** Der Zugriff auf bereits laufende Windows- oder Linux-Rechner (z. B. per `guacd` / Guacamole) ist nicht Teil von Keto. Keto orchestriert und streamt ausschließlich eigene Container-Workspaces im Cluster.
- **Keine Verwaltung ganzer VMs:** Workspaces sind gehärtete Linux-Container im Kubernetes-Cluster (keine KubeVirt-/Proxmox-VM-Orchestrierung im Kern).
- **Keine Gaming-/Matchmaking-Plattform im Kern:** Spezielle Turnier-, Lobby- oder Game-Launcher-Logik (z. B. für LAN-/Online-Multiplayer wie BFME) ist nicht Bestandteil von Keto und wird bei Bedarf als separate Plattform umgesetzt. Keto unterstützt jedoch **generisches GPU-Scheduling** (z. B. `nvidia.com/gpu`, `gpu.intel.com/i915`, AMD-GPUs) über Standard-Kubernetes-Ressourcen.

---

## 2. Leitprinzipien

1. **100 % Kubernetes-nativ (keine externe Datenbank):**
   Sämtliche Vorlagen, laufenden und gestoppten Workspaces, Quotas und Netzwerk-Profile werden als typisierte Kubernetes-CRDs (`keto.io/v1alpha1`) gespeichert. Dadurch entfällt der Betrieb einer separaten Datenbank (kein Postgres-Backup, keine Migrations-Drift), der Zustand ist jederzeit über `kubectl` sichtbar, und GitOps-Workflows (Flux, ArgoCD) funktionieren out-of-the-box.
2. **Ingress- & Cluster-agnostisch:**
   Keine harte Kopplung an Traefik `IngressRoute`, NGINX-Annotations oder eine bestimmte CNI. Keto bringt einen eigenen HTTP/WebSocket-Reverse-Proxy (`keto-proxy`) mit und arbeitet hinter jedem beliebigen Ingress-Controller, jeder Gateway-API-Implementierung und jedem Authentik Proxy Outpost.
3. **Zero-Trust & Defense-in-Depth:**
   Kein Workspace-Pod darf direkt aus dem Netz oder von anderen Benutzern erreichbar sein. Jede HTTP- und WebSocket-Verbindung wird am Edge (Outpost/OIDC), im `keto-proxy` (Ownership- & Share-Token-Prüfung), auf Netzwerkebene (`NetworkPolicy`) und auf Container-Ebene (Per-Session-Secret, gehärteter Pod ohne `ServiceAccount`-Token) abgesichert.
4. **Keine Kompromisse beim Funktionsumfang:**
   Lieber sauber und vollständig konzipiert als schnelle Abkürzungen. Ephemeral & Persistent, parallele Sessions, Quotas, Live-Boot-Fortschritt, Multi-Monitor, Session-Sharing, Admin-Konsole und Observability sind feste Bestandteile des Produkts.
5. **Einheitliches Designsystem (`Kronos`):**
   Das Frontend (`web/` auf Basis von Nuxt + TypeScript) übernimmt das Designkonzept und die Komponentenstruktur von [`Aelytud/Kronos`](https://github.com/Aelytud/Kronos) als Schablone, damit alle eigenen Plattform-Apps ein konsistentes Look-and-Feel teilen.

---

## 3. Vollständiger Funktionsumfang

### 3.1 Workspace-Katalog

- Übersichtliche Darstellung aller für den angemeldeten Benutzer freigegebenen Vorlagen (`WorkspaceTemplate`), gefiltert nach Authentik-Gruppen bzw. OIDC-Claims.
- **Kategorien, Suche & Tags** (z. B. *Desktop*, *Browser*, *Development*, *GPU*), eigene Icons und Beschreibungen.
- **Transparente Metadaten pro Vorlage:**
  - Persistenz-Modus (*Ephemeral* vs. *Persistent* inkl. Speichergröße)
  - Ressourcen-Profil (CPU, RAM, GPU)
  - **Live-Verfügbarkeit:** Bei GPU-Vorlagen oder speziellen `nodeSelector`-Anforderungen prüft Keto den aktuellen Cluster-Zustand und zeigt in der UI klar an, ob Kapazität verfügbar ist, ob alle GPU-Slots belegt sind oder ob entsprechende Nodes aktuell offline sind.

### 3.2 Ephemeral vs. Persistent Workspaces

- **Ephemeral (Wegwerf-Session):**
  - Ideal für isoliertes Surfen, einmalige Tests oder unvertrauenswürdige Dokumente.
  - Läuft ohne PVC (nur temporärer Pod-Speicher bzw. Memory-`emptyDir`).
  - Beim Beenden oder nach Ablauf des Idle-Timeouts werden Pod, Service, NetworkPolicy und Secret rückstandslos gelöscht.
- **Persistent (dauerhafter Arbeitsplatz):**
  - Nutzt ein benutzer- und vorlagenspezifisches Kubernetes-PVC (`ws-<user>-<template>`), das beim Stoppen des Pods erhalten bleibt und beim nächsten Start wieder eingehängt wird.
  - **Self-Service-Reset:** Sofern im Template erlaubt (`allowUserReset: true`), kann der Benutzer seinen persistenten Workspace direkt über die UI zurücksetzen (PVC sauber neu anlegen bzw. bereinigen, mit expliziter Sicherheitsabfrage).

### 3.3 Parallele Sessions & hierarchische Quotas

- Benutzer können mehrere Workspaces parallel betreiben (z. B. `desktop` + `browser`), bei Bedarf auch mehrere Instanzen derselben Vorlage (konfigurierbar).
- Durchsetzung von Limits über `WorkspaceQuota`-CRDs mit klarer Vererbungshierarchie (**User > Group > Default**):
  - Maximale gleichzeitige Workspaces (`maxConcurrentWorkspaces`)
  - Maximale persistente Workspaces (`maxPersistentWorkspaces`)
  - Maximale Gesamt-CPU, Gesamt-RAM, GPUs und PVC-Speicher
- In der UI sieht der Benutzer jederzeit seine aktuelle Quota-Auslastung.

### 3.4 Echtzeit-Kaltstart-Erlebnis & Prepulling

- Statt eines generischen Lade-Spinners streamt `keto-server` den exakten Pod-Lifecycle per **Server-Sent Events (SSE)** in ein dediziertes Boot-Overlay:
  1. `Pending` – Ressourcen & Quota geprüft, Pod wird vom Scheduler einem Node zugewiesen
  2. `PullingImage` – Container-Image wird geladen (inkl. K8s-Event-Meldungen)
  3. `Starting` – Container startet, Selkies-Healthcheck läuft
  4. `Ready` – Nahtlose Weiterleitung bzw. Einbettung des Streams
- **Optionales Image-Prepulling (`prepull: true`):** Für häufig genutzte Vorlagen hält `keto-operator` ein leichtgewichtiges DaemonSet-Prepulling bereit, sodass Images bereits auf den Nodes liegen und Kaltstarts auf wenige Sekunden sinken.

### 3.5 Keto Stream HUD (In-Session-Erlebnis)

Über dem Vollbild-Stream liegt ein unauffälliger, einklappbarer **HUD-Pill**, der das RDP-/Kasm-Erlebnis im Browser abrundet:

- **Vollbild & Display-Steuerung:** Vollbild-Toggle, automatisches Fenster-Resize / HiDPI, Tastatur-Shortcuts.
- **Multi-Monitor:** Unterstützung für sekundäre Selkies-Displays (`#display2-right` etc.) als eigenes Pop-out-Fenster.
- **Idle-Timer & Verlängern:** Sichtbarer Countdown vor dem automatischen Idle-Shutdown (z. B. Warnung 5 Minuten vor Ablauf) mit einem **„Session verlängern“**-Button, der den Timer sofort zurücksetzt.
- **Session-Sharing:** Schneller Zugriff auf das Share-Modal zum Erzeugen/Widerrufen von Einladungs-Links.
- **Lifecycle-Aktionen:** Verbindung trennen (Workspace läuft bis Idle-Timeout weiter), Workspace sofort stoppen oder (bei Persistent) zurücksetzen.

*(Video via `pixelflux`, Audio/Mikrofon via `pcmflux`/Opus, Zwischenablage und Datei-Up-/Download werden nativ über Selkies 2.x bereitgestellt.)*

### 3.6 Session-Sharing (`Viewer` & `Controller`)

- Besitzer einer laufenden Session können zeitlich begrenzte Share-Links für andere authentifizierte Benutzer generieren:
  - **`Viewer` (Read-Only):** Ideal für Support, Demos oder Pair-Reviews. Eingaben (Maus/Tastatur) werden über den **Selkies Token Mode** (`POST /api/tokens`) serverseitig im Container unterbunden (Fallback auf `#shared` für Standard-LSIO-Images).
  - **`Controller` (Co-Control):** Gemeinsame Steuerung desselben Desktops.
- Jeder Share-Grant wird im `Workspace`-CRD mit Rolle, Ablaufzeit (`expiresAt`) und Ersteller hinterlegt und lässt sich jederzeit einzeln widerrufen.

### 3.7 Admin-Konsole

Für Benutzer mit Admin-Rolle bietet `keto-web` eine vollwertige Verwaltungsansicht:

- **Live-Sessions:** Übersicht über alle aktiven und gestoppten Workspaces über alle Benutzer hinweg – inkl. aktiver Verbindungen, Laufzeit, Pod-Phase, K8s-Events und **Force-Stop**.
- **Cluster- & GPU-Kapazität:** Live-Auslastung von CPU, RAM, Storage und GPU-Nodes auf einen Blick.
- **Visueller CRD-Editor + YAML-Ansicht:**
  - `WorkspaceTemplate`, `WorkspaceQuota` und `WorkspaceNetworkPolicy` lassen sich komfortabel per Formular oder direkt als YAML erstellen und bearbeiten.
  - **GitOps-Erkennung:** CRDs, die über Flux oder ArgoCD verwaltet werden (erkannt an gängigen Labels/Annotations wie `kustomize.toolkit.fluxcd.io/*`, `argocd.argoproj.io/*`), werden automatisch als **GitOps-managed** markiert und vor versehentlichem Überschreiben in der UI geschützt.

### 3.8 Generischer GPU-Support

- Vorlagen definieren GPU-Bedarf über reguläre Kubernetes Extended Resources (`nvidia.com/gpu`, `gpu.intel.com/i915`, `amd.com/gpu`) sowie optionale `nodeSelector` und `tolerations`.
- Keine Sonderlogik im Broker nötig: Durch das generische Ressourcen-Modell funktionieren GPU-Workspaces sowohl mit 1:1-Passthrough als auch mit NVIDIA Time-Slicing oder MIG auf Cluster-Ebene.

### 3.9 Observability & optionale Erweiterungen

- **Prometheus `/metrics`:** Export von Metriken zu aktiven Workspaces, Kaltstart-Dauern (Histogramm), aktiven WebSocket-Verbindungen, Proxy-Durchsatz, Quota-Ablehnungen und GPU-Belegung.
- **Strukturierte Logs:** JSON-Logs in allen Rust-Komponenten (`tracing`).
- **WebRTC / TURN (optional):** Primär nutzt Keto WebSocket/WSS über `keto-proxy` (kein zusätzlicher Port- oder TURN-Bedarf). Für Umgebungen mit extremen Latenzanforderungen lassen sich WebRTC und ein `coturn`-Endpunkt optional in Template und Helm Chart aktivieren.

---

## 4. Tech-Stack & Kronos-Integration

| Schicht | Auswahl | Begründung |
|---|---|---|
| **Backend & K8s-Operator** | **Rust** (`axum`, `kube-rs`, `tokio-tungstenite`, `tower`) | Speichersicher, minimaler Ressourcenbedarf, erstklassige Kubernetes-Operator-Bibliothek (`kube-rs`) und performantes Async-WebSocket-Proxying. |
| **Frontend** | **Nuxt + TypeScript** (`web/`) | Typsicheres SSR/SPA-Framework; setzt auf dem Designkonzept und der Komponentenstruktur von [`Aelytud/Kronos`](https://github.com/Aelytud/Kronos) auf. |
| **Streaming-Engine** | **Selkies 2.x** (`pixelflux`, `pcmflux`) | Modernes, browser-natives Streaming-Protokoll (WebSockets + WebCodecs/Opus), breite Container-Basis durch LinuxServer.io und offizielle Selkies-Images. |
| **Konfiguration & Deployment** | **YAML** (CRDs `keto.io/v1alpha1`, Helm Chart) | Standardisiertes Kubernetes-Packaging für Flux, ArgoCD und `helm install`. |

---

## 5. Umsetzungs-Meilensteine

| Meilenstein | Fokus | Kernergebnisse |
|---|---|---|
| **M0 – Fundament & Repo-Aufbau** | Projektstruktur & Tooling | Rust-Cargo-Workspace, CRD-Typen + Schema-Generator (`keto-crds`), Helm-Chart-Grundgerüst, Nuxt/TS-Frontend-Grundgerüst nach `Kronos`, lokale Dev-Umgebung (`kind`/`k3s`) & CI. |
| **M1 – Core Engine** | Operator, Proxy & Auth | `keto-operator` (Ephemeral/Persistent Pods & PVCs, NetworkPolicies, Per-Session-Secrets, Pod-Hardening), `keto-proxy` (Subdomain & Pfad, Ownership-Check, Idle-Tracking), `keto-auth` (Authentik Proxy Outpost + natives OIDC). |
| **M2 – Volles User-Erlebnis** | End-to-End Workspace-UX | Workspace-Katalog, Meine Workspaces, SSE-Live-Boot-Overlay, Keto Stream HUD, PVC-Reset, parallele Sessions, Idle-Warnung & Verlängern. |
| **M3 – Quotas, Sharing & Admin** | Governance & Betrieb | `WorkspaceQuota` & `WorkspaceNetworkPolicy`, Session-Sharing (`Viewer`/`Controller` via Selkies Token Mode), Admin-Dashboard inkl. CRD-Editor mit GitOps-Erkennung, Prometheus-Metriken. |
| **M4 – Advanced & Release-Reife** | Performance & Auslieferung | Image-Prepulling (`prepull: true`), Multi-Monitor (`#display2-right`), generischer GPU-Support inkl. Node-Verfügbarkeit, optionales WebRTC/TURN, vollständige Doku & OCI-Helm-Chart-Release. |
