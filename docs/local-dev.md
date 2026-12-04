# Keto – Local Development & Deployment Guide

This guide walks through running Keto locally against a `kind` or `k3s` Kubernetes cluster.

---

## 1. Prerequisites

- Rust toolchain (`1.95+` via `rustup`)
- Node.js (`22+` / `24+`) & `npm`
- `kubectl` and `helm` (`v3.14+` / `v4`)
- Local Kubernetes cluster (`kind` or `k3s`)

---

## 2. Create Cluster & Install CRDs

```bash
# Create namespaces
kubectl create namespace keto-system
kubectl create namespace keto-workspaces
kubectl label namespace keto-workspaces \
  pod-security.kubernetes.io/enforce=baseline \
  pod-security.kubernetes.io/audit=restricted

# Export and apply CRDs directly from Rust definitions
cargo run --bin keto -- crds | kubectl apply -f -

# Apply example network policies, quotas, and templates
kubectl apply -n keto-system -f examples/network-policies/
kubectl apply -n keto-system -f examples/quotas/
kubectl apply -n keto-system -f examples/templates/
```

---

## 3. Run the Backend (`keto all`)

For rapid local development against your kubeconfig context (`dev` auth bypasses edge OIDC/Outpost and uses path routing via `http://localhost:8081/s/<id>/`):

```bash
KETO_LOG_FORMAT=pretty \
KETO_AUTH_MODE=dev \
KETO_STREAM_ROUTING_MODE=path \
KETO_PUBLIC_BASE_URL=http://localhost:3000 \
KETO_PROXY_PUBLIC_BASE_URL=http://localhost:8081 \
cargo run --bin keto -- all
```

Services exposed locally:
- `keto-server` REST & SSE API: `http://127.0.0.1:8080`
- `keto-proxy` HTTP/WebSocket stream proxy: `http://127.0.0.1:8081`
- `keto-proxy` metrics/health: `http://127.0.0.1:9092/metrics`
- `keto-operator` metrics/health: `http://127.0.0.1:9091/metrics`

---

## 4. Run the Frontend (`web/`)

```bash
cd web
npm install
npm run dev
```

Open `http://localhost:5173`. Vite proxies `/api/*` and `/auth/*` requests to `http://127.0.0.1:8080` (override via `KETO_API_TARGET`).

> **Local KronosUI development:** `web/package.json` references the packed `@aelytud/kronos-ui` tarball in `../../KronosUI/.local-pkgs/` so installs work without symlinks across drives (including exFAT). Run `npm run pack:local` in `KronosUI` after updating Kronos components, or switch to `"^0.1.0"` with `web/.npmrc` once published to your GitLab npm registry.

---

## 5. Production Authentication Modes

### Mode A: Authentik Proxy Outpost (`trusted-proxy`)

1. Configure your Authentik Proxy Outpost in front of `keto.example.com` and `*.ws.example.com`.
2. In Helm `values.yaml`:
   ```yaml
   auth:
     mode: trusted-proxy
     trustedProxy:
       trustedCidrs:
         - "10.42.0.0/16" # Ingress / Outpost pod CIDR
       sharedSecretHeader: "X-Keto-Outpost-Secret"
       sharedSecretValue: "<strong-random-secret>"
   ```

### Mode B: Native OIDC (`oidc`)

```yaml
auth:
  mode: oidc
  sessionSecret: "<32+-byte-random-secret>"
  cookieDomain: ".example.com" # Share cookie across portal + *.ws subdomains
  oidc:
    issuerUrl: "https://auth.example.com/application/o/keto/"
    clientId: "keto"
    clientSecret: "<client-secret>"
    redirectUrl: "https://keto.example.com/auth/callback"
    groupsClaim: "groups"
```

---

## 6. Helm Chart Deployment

```bash
helm lint deploy/charts/keto
helm upgrade --install keto deploy/charts/keto \
  --namespace keto-system \
  --create-namespace \
  -f my-values.yaml
```
