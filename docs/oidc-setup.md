# Keto – Native OpenID Connect Setup (`oidc`)

When no Authentik Proxy Outpost is deployed in front of your cluster, **Keto** can authenticate users directly using **OpenID Connect (Authorization Code Flow + PKCE)** against Authentik, Keycloak, PocketID, or any standard OIDC provider.

---

## 1. Register an OIDC Client in Your IdP

Configure a new OAuth2 / OIDC client with:
- **Client Type:** Confidential (or Public with PKCE)
- **Redirect URI:** `https://keto.example.com/auth/callback`
- **Scopes:** `openid`, `profile`, `email`, `groups`
- **Claims:** Ensure the ID token or UserInfo endpoint emits the user's groups under the `groups` claim (array of strings or `|`-delimited string).

---

## 2. Configure Helm Values

In `oidc` mode, `keto-server` and `keto-proxy` validate AES-256-GCM encrypted `HttpOnly` session cookies signed/encrypted with the shared `auth.sessionSecret`.

If you use **subdomain stream isolation** (`*.ws.example.com`), set `auth.cookieDomain` to the parent domain (`.example.com`) so browsers present `keto_session` to both `keto.example.com` and `<workspace>.ws.example.com`:

```yaml
routing:
  mode: subdomain
  publicBaseUrl: "https://keto.example.com"
  streamBaseDomain: "ws.example.com"
  streamScheme: "https"

auth:
  mode: oidc
  adminGroups:
    - admins
    - keto-admins
  sessionCookieName: keto_session
  sessionTtlSecs: 28800
  cookieSecure: true
  cookieDomain: ".example.com"
  sessionSecret: "<generate-with-openssl-rand-hex-32>"
  oidc:
    issuerUrl: "https://auth.example.com/application/o/keto/"
    clientId: "keto"
    clientSecret: "<oidc-client-secret>"
    redirectUrl: "https://keto.example.com/auth/callback"
    scopes:
      - openid
      - profile
      - email
      - groups
    groupsClaim: "groups"
    postLoginRedirect: "/"
```

> **Tip:** For clusters using GitOps (Flux/ArgoCD), store `KETO_SESSION_SECRET` and `KETO_OIDC_CLIENT_SECRET` in an ExternalSecret / SealedSecret and pass its name via `auth.existingSecret`.

---

## 3. Auth Endpoints Provided by `keto-server`

- `GET /auth/login` – Generates PKCE challenge + encrypted `keto_oidc_tx` state cookie and redirects to the IdP.
- `GET /auth/callback` – Verifies state, exchanges code with PKCE verifier, verifies ID token & nonce, resolves groups (with automatic UserInfo fallback), and sets the encrypted `keto_session` cookie.
- `POST /auth/logout` – Clears the `keto_session` cookie.
