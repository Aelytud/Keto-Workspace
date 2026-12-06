# Configuration

Keto reads one YAML file, `keto.yaml`. The location comes from `--config` or `KETO_CONFIG`
(the Helm chart sets `/etc/keto/keto.yaml`). All roles (`serve`, `operator`, `proxy`, `all`)
read the same file. The JSON Schema is [`keto.schema.json`](keto.schema.json). Editors pick it up
through the `# yaml-language-server: $schema=…` line in the examples.

The platform sections `server`, `auth` and `telemetry`, the environment overrides
(`KETO_<SECTION>__<KEY>`) and the validation rules are shared by every Kronos app. They are
described in
[KronosUI/docs/platform/configuration.md](https://github.com/Aelytud/KronosUI/blob/main/docs/platform/configuration.md)
and [authentication.md](https://github.com/Aelytud/KronosUI/blob/main/docs/platform/authentication.md).

```bash
keto validate-config --config examples/keto.yaml   # load + validate (incl. env overrides)
keto schema --output docs/keto.schema.json          # regenerate the schema
keto crds --output deploy/charts/keto/crds          # regenerate the CRDs
```

## Examples

| File | Use |
| --- | --- |
| [`examples/keto.yaml`](../examples/keto.yaml) | Production: Authentik OIDC, subdomain streams |
| [`examples/keto.forward-auth.yaml`](../examples/keto.forward-auth.yaml) | Behind the Authentik proxy outpost, path streams |
| [`examples/keto.dev.yaml`](../examples/keto.dev.yaml) | Local development against a dev cluster, no IdP |

## Secrets (environment only)

| Variable | When |
| --- | --- |
| `KETO_AUTH__SESSION__SECRET` | OIDC or local accounts (≥ 32 chars, `openssl rand -base64 48`) |
| `KETO_AUTH__OIDC__CLIENT_SECRET` | OIDC with a confidential client |
| `KETO_AUTH__FORWARD_AUTH__SHARED_SECRET` | optional, forward auth defence in depth |
| `KETO_OPERATOR__WEBRTC__TURN_SHARED_SECRET` | WebRTC with TURN (coturn `--static-auth-secret`) |

## Keto sections

| Section | Content |
| --- | --- |
| `kubernetes` | `system_namespace` (CRDs, control plane), `workspaces_namespace` (workspace pods). Set by the chart from `namespaces.*`. |
| `streams` | `routing_mode` (`subdomain` \| `path`), `base_domain` (`<id>.<base_domain>`), `scheme`, `proxy_public_url` (path mode: public URL of the proxy, `<url>/s/<id>/`) |
| `operator` | `reconcile_interval_secs`, `prepull_enabled`, `prepull_pause_image`, `webrtc.*` (TURN), `leader_election.*` (required for more than one operator replica) |
| `proxy` | `bind` (default `0.0.0.0:8081`), `routing_mode` (`both` \| `subdomain` \| `path`: which requests the proxy accepts), `activity_flush_interval_secs` |

## Keto-specific rules

- **Subdomain streams with sessions need `auth.session.cookie_domain`.** The browser only sends
  the session cookie to `<id>.ws.example.com` when it is scoped to the parent domain
  (`example.com`). Without sessions (forward auth only) the outpost cookie does the job.
- **Path streams need `streams.proxy_public_url`.**
- `proxy.bind` must differ from `server.bind` and `server.admin_bind` (`keto all` runs all three).

## Migrating from the pre-Kronos format

The old camelCase file and `KETO_*` variables are gone. Mapping:

| Old | New |
| --- | --- |
| `auth.mode: trusted-proxy` + `trustedProxy.trustedCidrs` | `auth.forward_auth.enabled: true` + `auth.forward_auth.trusted_proxies` |
| `auth.trustedProxy.sharedSecretHeader/Value` | `auth.forward_auth.shared_secret_header` / `KETO_AUTH__FORWARD_AUTH__SHARED_SECRET` |
| `auth.mode: oidc` + `oidc.issuerUrl/clientId/clientSecret` | `auth.oidc.enabled: true`, `issuer_url`, `client_id`, `KETO_AUTH__OIDC__CLIENT_SECRET` |
| `auth.oidc.redirectUrl` (`/auth/callback`) | derived: `<server.public_url>/api/v1/auth/oidc/callback` |
| `auth.adminGroups` | `auth.roles.admin` |
| `auth.sessionSecret` / `KETO_SESSION_SECRET` | `KETO_AUTH__SESSION__SECRET` |
| `auth.cookieDomain` | `auth.session.cookie_domain` |
| `auth.mode: dev` / `KETO_AUTH_MODE=dev` | `auth.dev.enabled: true` |
| `routing.mode`, `streamBaseDomain`, `streamScheme`, `proxyPublicBaseUrl` | `streams.routing_mode`, `base_domain`, `scheme`, `proxy_public_url` |
| `routing.publicBaseUrl` | `server.public_url` |
| `logging.level/format`, `KETO_LOG_*` | `telemetry.log_level/log_format` |
| per-role metrics ports (9091, 9092) | one admin port per process, `server.admin_bind` (`:9090`) |
| `GET /api/v1/me` | `GET /api/v1/auth/me` (user) + `GET /api/v1/quota` (quota) |
| `/auth/login`, `/auth/callback`, `/auth/logout` | `/api/v1/auth/*` (Kronos) |
