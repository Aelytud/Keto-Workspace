# Keto – Authentik Proxy Outpost Setup (`trusted-proxy`)

This guide configures **Keto** behind an **Authentik Proxy Outpost** using subdomain isolation (`keto.example.com` for the portal and `*.ws.example.com` for workspace streams).

---

## 1. Prerequisites

- Wildcard DNS pointing both `keto.example.com` and `*.ws.example.com` to your Ingress Controller or Gateway.
- Wildcard TLS certificate covering `keto.example.com` and `*.ws.example.com` (e.g. via `cert-manager` DNS-01).
- Authentik installed in your cluster (or accessible via an embedded/Kubernetes Proxy Outpost).

---

## 2. Create the Authentik Proxy Provider

1. In Authentik Admin (`Applications -> Providers`), create a **Proxy Provider**:
   - **Mode:** `Forward auth (domain level)`
   - **Authentication flow:** `default-authentication-flow`
   - **External host:** `https://keto.example.com`
   - **Cookie domain:** `example.com` (shares the outpost SSO cookie across `keto.example.com` and `*.ws.example.com`)
2. Bind the provider to an Application (`Keto Workspaces`) and add it to your **Kubernetes Outpost**.
3. Ensure your group claims include users (e.g. `workspace-users`) and administrators (e.g. `admins` or `keto-admins`).

---

## 3. Configure Ingress / ForwardAuth

Attach your Ingress Controller's ForwardAuth annotations to the Keto Ingress in `values.yaml`. Example for **ingress-nginx**:

```yaml
ingress:
  enabled: true
  className: nginx
  portalHost: "keto.example.com"
  streamWildcardHost: "*.ws.example.com"
  annotations:
    nginx.ingress.kubernetes.io/auth-url: "http://ak-outpost-keto.authentik.svc.cluster.local:9000/outpost.goauthentik.io/auth/nginx"
    nginx.ingress.kubernetes.io/auth-signin: "https://keto.example.com/outpost.goauthentik.io/start?rd=$escaped_request_uri"
    nginx.ingress.kubernetes.io/auth-response-headers: "Set-Cookie,X-authentik-username,X-authentik-groups,X-authentik-email,X-authentik-name,X-authentik-uid"
    nginx.ingress.kubernetes.io/proxy-read-timeout: "3600"
    nginx.ingress.kubernetes.io/proxy-send-timeout: "3600"
  tls:
    - secretName: keto-wildcard-tls
      hosts:
        - keto.example.com
        - "*.ws.example.com"
```

---

## 4. Configure Keto Helm Values (Zero-Trust Header Verification)

`keto-auth` validates **both** the TCP peer IP against `trustedCidrs` (fail-closed) and an optional constant-time shared secret header:

```yaml
routing:
  mode: subdomain
  publicBaseUrl: "https://keto.example.com"
  streamBaseDomain: "ws.example.com"
  streamScheme: "https"

auth:
  mode: trusted-proxy
  adminGroups:
    - admins
    - keto-admins
  trustedProxy:
    # Restrict strictly to your Ingress Controller / Gateway pod CIDR
    trustedCidrs:
      - "10.42.0.0/16"
    sharedSecretHeader: "X-Keto-Outpost-Secret"
    sharedSecretValue: "<strong-random-32-byte-secret>"
    usernameHeader: "X-authentik-username"
    uidHeader: "X-authentik-uid"
    emailHeader: "X-authentik-email"
    groupsHeader: "X-authentik-groups"
    groupsSeparator: "|"
```

> **Security Note:** Never leave `trustedCidrs` empty in production—`keto-auth` intentionally fails closed with `401 Unauthorized` when no trusted peer CIDR is configured or when a request arrives from an untrusted source IP.
