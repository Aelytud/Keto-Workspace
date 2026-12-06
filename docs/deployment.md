# Deployment

Keto runs on Kubernetes only. The Helm chart in [`deploy/charts/keto`](../deploy/charts/keto)
follows the shared Kronos chart layout
([KronosUI/docs/platform/delivery.md](https://github.com/Aelytud/KronosUI/blob/main/docs/platform/delivery.md)).
Keto adds namespaces, CRDs, RBAC and three backend roles of the same image.

## Helm

```bash
kubectl create namespace keto-system
kubectl -n keto-system create secret generic keto-env \
  --from-literal=KETO_AUTH__SESSION__SECRET="$(openssl rand -base64 48)" \
  --from-literal=KETO_AUTH__OIDC__CLIENT_SECRET=…

helm install keto oci://ghcr.io/aelytud/charts/keto -n keto-system -f values.yaml
```

```yaml
# values.yaml
config:            # rendered verbatim to /etc/keto/keto.yaml (see configuration.md)
  server:
    public_url: https://keto.example.com
    trusted_proxies: ["10.42.0.0/16"]
  auth:
    roles: { admin: [admins, keto-admins] }
    session: { cookie_domain: example.com }
    oidc:
      enabled: true
      issuer_url: https://auth.example.com/application/o/keto/
      client_id: keto
  streams:
    routing_mode: subdomain
    base_domain: ws.example.com
secrets:
  existingSecret: keto-env
ingress:
  enabled: true
  className: nginx
  host: keto.example.com
  streamHost: "*.ws.example.com"
  annotations:
    nginx.ingress.kubernetes.io/proxy-read-timeout: "3600"
    nginx.ingress.kubernetes.io/proxy-send-timeout: "3600"
  tls:
    - secretName: keto-wildcard-tls
      hosts: [keto.example.com, "*.ws.example.com"]
```

| Workload | Command | Ports | Notes |
| --- | --- | --- | --- |
| `keto-server` | `serve` | `http` 8080, `admin` 9090 | `/api/v1` |
| `keto-operator` | `operator` | `admin` 9090 | more than 1 replica only with `config.operator.leader_election.enabled` |
| `keto-proxy` | `proxy` | `stream` 8081, `admin` 9090 | `/s/<id>/` and `<id>.<streams.base_domain>` |
| `keto-web` | nginx | `http` 8080 | SPA |

Routing: `/api/` → server, `/s/` → proxy, `/` → web, and the stream wildcard host → proxy.
WebSockets need long proxy timeouts on the ingress.

- **CRDs** live in `crds/`. Helm installs them once and never upgrades them; after an upgrade run
  `keto crds | kubectl apply --server-side -f -` (or install with `--skip-crds` and manage them via GitOps).
- **Namespaces:** `keto-workspaces` is created by the chart with Pod Security `baseline` and a
  default-deny ingress NetworkPolicy. The operator adds per-workspace policies that only admit the proxy.
- **RBAC:** each role has its own ServiceAccount and least-privilege Roles (see `templates/rbac.yaml`).
- **Metrics:** `metrics.serviceMonitor.enabled` scrapes the admin port of all three roles.
- **TURN:** `coturn.enabled` deploys coturn with `KETO_OPERATOR__WEBRTC__TURN_SHARED_SECRET`.

## Authentik

The generic steps (OIDC provider, proxy outpost, group mapping) are in
[KronosUI/docs/platform/authentication.md](https://github.com/Aelytud/KronosUI/blob/main/docs/platform/authentication.md).
Keto adds the following:

### OIDC (recommended)

- Redirect URI: `https://keto.example.com/api/v1/auth/oidc/callback`.
- Scopes `openid profile email groups`.
- For subdomain streams set `auth.session.cookie_domain` to the parent domain, so the stream proxy
  on `<id>.ws.example.com` receives the session. The cookie then cannot use the `__Host-` prefix;
  it stays `Secure`, `HttpOnly` and `SameSite=Lax`.

### Proxy outpost (forward auth)

- Proxy provider in *Forward auth (domain level)* mode, cookie domain `example.com`, so the
  outpost protects both `keto.example.com` and `*.ws.example.com`.
- The ingress forwards `X-authentik-uid,X-authentik-username,X-authentik-name,X-authentik-email,X-authentik-groups`.
  `server.trusted_proxies` and `auth.forward_auth.trusted_proxies` must contain the ingress pod CIDR.
  Requests from any other peer are rejected (fail closed).

ingress-nginx example:

```yaml
ingress:
  annotations:
    nginx.ingress.kubernetes.io/auth-url: http://ak-outpost-keto.authentik.svc.cluster.local:9000/outpost.goauthentik.io/auth/nginx
    nginx.ingress.kubernetes.io/auth-signin: https://keto.example.com/outpost.goauthentik.io/start?rd=$escaped_request_uri
    nginx.ingress.kubernetes.io/auth-response-headers: Set-Cookie,X-authentik-uid,X-authentik-username,X-authentik-name,X-authentik-email,X-authentik-groups
```

### Autoland widget

Autoland's Keto widget (`server_proxy` mode) calls Keto with Kronos forward-auth headers. Add the
Autoland pod CIDR to `auth.forward_auth.trusted_proxies` and set the same shared secret on both sides.

## Sessions

Sessions are stateless: an AES-256-GCM-encrypted, chunked session cookie. Every replica of
server and proxy must use the same `KETO_AUTH__SESSION__SECRET`. Rotating it signs everyone out.
