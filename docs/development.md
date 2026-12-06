# Development

Requirements: the Rust toolchain from `rust-toolchain.toml` (installed by rustup automatically),
Node 24, `kubectl`, `helm`, a local cluster (kind or k3d), and a checkout of
[KronosUI](https://github.com/Aelytud/KronosUI) next to this repo until the Kronos crates are
consumed via git tag.

```bash
# KronosUI/packages/ui: build the local kronos-ui package once
(cd ../KronosUI/packages/ui && npm ci && npm run pack:local)

# cluster preparation (current kubeconfig context)
kubectl create namespace keto-system
kubectl create namespace keto-workspaces
cargo run --bin keto -- crds | kubectl apply --server-side -f -
kubectl apply -n keto-system -f examples/network-policies/ -f examples/quotas/ -f examples/templates/

cargo run --bin keto -- all --config examples/keto.dev.yaml   # API :8080, proxy :8081, admin :9090
(cd web && npm install && npm run dev)                        # http://localhost:5173
```

`keto.dev.yaml` enables `auth.dev`: every request is the user `alex` (groups `workspace-users`,
`admins`). Streams use path routing through `http://localhost:8081/s/<id>/`. The Vite dev
server proxies `/api` to `127.0.0.1:8080`.

## Checks (same as CI)

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo run --bin keto -- schema --output docs/keto.schema.json   # commit when changed
cargo run --bin keto -- crds --output deploy/charts/keto/crds   # commit when changed
(cd web && npm run check && npm run lint:kronos && npm run build)
helm lint --strict deploy/charts/keto
```

## Layout

| Path | Content |
| --- | --- |
| `crates/keto-core` | `Config` (all sections + validation), CRD types `keto.io/v1alpha1`, quantities |
| `crates/keto-operator` | Reconciler, leader election, prepull DaemonSet, idle/TTL handling |
| `crates/keto-server` | `/api/v1` routes (catalog, workspaces + SSE, shares, quota, admin) |
| `crates/keto-proxy` | Authenticating HTTP/WebSocket stream proxy, workspace cache, activity reporting |
| `crates/keto-cli` | `keto` binary: `serve`, `operator`, `proxy`, `all`, `crds`, `validate-config`, `schema`, `hash-password` |
| `web/` | SvelteKit SPA (`lib/api`, `lib/state`, `lib/types`, `routes/login`) |
