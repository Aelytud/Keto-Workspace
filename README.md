# Keto

**Keto** ist eine 100 % Kubernetes-native Plattform zum Streamen von Linux-Desktops und einzelnen Anwendungen in den Browser – auf Basis von **Selkies 2.x**. Ziel ist eine saubere, kompromisslose Open-Source-Alternative zu Kasm Workspaces, gebaut für den Betrieb in Kubernetes-Clustern ohne externe Datenbank und ohne Ingress-Controller-Lock-in.

---

## Leitprinzipien

- **100 % Kubernetes-nativ:** Der gesamte Zustand, alle Vorlagen, Quotas und Netzwerk-Profile leben als typisierte Kubernetes-CRDs (`keto.io/v1alpha1`). Perfekt kompatibel mit GitOps (Flux, ArgoCD) und gleichzeitig über die Admin-UI verwaltbar.
- **Ingress- & Cluster-agnostisch:** Keto bringt einen eigenen HTTP/WebSocket-Stream-Proxy (`keto-proxy`) mit und funktioniert hinter jedem Ingress-Controller, jeder Gateway-API-Implementierung und jedem **Authentik Proxy Outpost**.
- **Zero-Trust & Defense-in-Depth:** Jede Session-Anfrage wird auf vier Ebenen abgesichert – Edge/Outpost-Auth, Proxy-Ownership-Prüfung, Kubernetes-`NetworkPolicy` und Container-Hardening inkl. Per-Session-Secret.
- **Kasm-Erlebnis ohne Kompromisse:** Ephemeral & Persistent Workspaces, parallele Sessions, hierarchische Quotas, Live-Kaltstart-Fortschritt, Multi-Monitor, Session-Sharing (`Viewer` & `Controller`), Admin-Konsole und generischer GPU-Support.
- **Einheitliches Design (`Kronos`):** Das Nuxt-Frontend nutzt das Komponentensystem und Designkonzept von [`Aelytud/Kronos`](https://github.com/Aelytud/Kronos) als Vorlage.

---

## Tech-Stack

| Bereich | Technologie |
|---|---|
| **Backend & Operator** | Rust (`axum`, `kube-rs`, `tokio-tungstenite`, `tower`) |
| **Frontend** | Nuxt + TypeScript (nach `Kronos`-Designkonzept) |
| **Streaming** | Selkies 2.x (`pixelflux` / `pcmflux`, WebSocket-first, optional WebRTC/TURN) |
| **Deployment & Config** | Kubernetes CRDs (`keto.io/v1alpha1`), Helm Chart, YAML / GitOps |

---

## Geplante Repository-Struktur

```text
Keto/
├── crates/
│   ├── keto-crds/        # Typisierte CRDs (keto.io/v1alpha1) + YAML/Schema-Generator
│   ├── keto-auth/        # Pluggable Auth: Trusted Proxy (Authentik Outpost) + Native OIDC
│   ├── keto-operator/    # kube-rs Controller (Pods, PVCs, Services, NetPols, Idle-GC, Prepull)
│   ├── keto-server/      # Axum Control-Plane API, SSE, RBAC, Quotas, Sharing
│   ├── keto-proxy/       # HTTP/WebSocket Auth-Proxy, Activity-Tracking, Metrics
│   └── keto-cli/         # Gemeinsames Binary (operator | server | proxy | all | crds)
├── web/                  # Nuxt + TypeScript Frontend (Kronos-Designsystem)
├── deploy/
│   └── charts/keto/      # Offizielles Helm Chart (CRDs, RBAC, NetworkPolicies, Ingress/Gateway)
├── examples/             # Beispiel-Templates (Webtop, Browser, IDE, GPU-Desktop)
└── docs/                 # Konzept, Architektur & Umsetzungsplan
```

---

## Roadmap (Meilensteine)

- **M0 – Fundament & Repo-Aufbau:** Cargo-Workspace, CRD-Typen & Schema-Generator, Helm-Chart- und Nuxt/TS-Grundgerüst, lokale Dev-Umgebung (`kind`/`k3s`) + CI.
- **M1 – Core Engine:** `keto-operator` (Ephemeral & Persistent Pods/PVCs, NetworkPolicies, Per-Session-Secrets), `keto-proxy` (Subdomain & Pfad, Ownership-Check, Idle-Tracking), `keto-auth` (Authentik Outpost + natives OIDC).
- **M2 – Volles User-Erlebnis:** Workspace-Katalog, Meine Workspaces, SSE-Live-Boot-Overlay, Keto Stream HUD, PVC-Reset, parallele Sessions, Idle-Warnung & Verlängern.
- **M3 – Quotas, Sharing & Admin:** `WorkspaceQuota` & `WorkspaceNetworkPolicy`, Session-Sharing (`Viewer`/`Controller`), Admin-Dashboard (Live-Sessions, Cluster-/GPU-Kapazität, CRD-Editor mit GitOps-Erkennung), Prometheus-Metriken.
- **M4 – Advanced & Release-Reife:** Image-Prepulling (`prepull: true`), Multi-Monitor, generischer GPU-Support (NVIDIA/Intel/AMD), optionales WebRTC/TURN, vollständige Doku & OCI-Helm-Chart-Release.

---

## Dokumentation

- [Produkt- & Fachkonzept](docs/concept.md) – Vision, Abgrenzung, Funktionsumfang, UX und Meilensteine
- [Technische Architektur](docs/architecture.md) – Komponenten, CRD-Datenmodell (`keto.io/v1alpha1`), 4-Schichten-Security, Selkies-2.x-Integration und Deployment
- [Umsetzungsplan](docs/plan.md) – Detaillierte Arbeitspakete, Abhängigkeiten und Abnahmekriterien für M0–M4
