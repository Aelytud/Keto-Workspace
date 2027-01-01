use axum::Json;
use axum::extract::State;
use serde_json::{Map, Value, json};

use crate::routes::ServerState;

fn extend_object(dst: &mut Map<String, Value>, src: Value) {
    if let Value::Object(map) = src {
        dst.extend(map);
    }
}

fn components_doc() -> Value {
    json!({
        "securitySchemes": {
            "bearerAuth": {
                "type": "http",
                "scheme": "bearer",
                "bearerFormat": "kt_...",
                "description": "Personal API token created via POST /api/v1/tokens or API tokens page."
            },
            "sessionCookie": {
                "type": "apiKey",
                "in": "cookie",
                "name": "kronos_session",
                "description": "Encrypted session cookie issued via /api/v1/auth/login or OIDC callback."
            }
        },
        "schemas": {
            "ProblemDetails": {
                "type": "object",
                "required": ["code", "status"],
                "properties": {
                    "type": { "type": "string" },
                    "title": { "type": "string" },
                    "status": { "type": "integer" },
                    "code": { "type": "string" },
                    "detail": { "type": "string" },
                    "errors": {
                        "type": "array",
                        "items": {
                            "type": "object",
                            "properties": {
                                "field": { "type": "string" },
                                "message": { "type": "string" }
                            }
                        }
                    }
                }
            },
            "CreateTokenRequest": {
                "type": "object",
                "required": ["name"],
                "properties": {
                    "name": { "type": "string", "minLength": 1, "maxLength": 64 },
                    "scopes": {
                        "type": ["array", "null"],
                        "items": { "type": "string" },
                        "description": "Optional permission allow-list; null grants full account permissions."
                    },
                    "expiresInDays": {
                        "type": ["integer", "null"],
                        "minimum": 1,
                        "maximum": 3650
                    }
                }
            },
            "CreateWorkspaceRequest": {
                "type": "object",
                "required": ["templateRef"],
                "properties": {
                    "templateRef": { "type": "string" },
                    "choice": { "type": "string", "description": "One of the template's choices" }
                }
            },
            "CreateShareRequest": {
                "type": "object",
                "required": ["role"],
                "properties": {
                    "role": { "type": "string", "enum": ["Viewer", "Controller"] },
                    "expiresInMinutes": { "type": "integer", "minimum": 1, "maximum": 10080, "default": 120 },
                    "allowedUsers": { "type": "array", "items": { "type": "string" } }
                }
            },
            "UpsertCrdRequest": {
                "type": "object",
                "properties": {
                    "yaml": { "type": ["string", "null"] },
                    "object": { "type": ["object", "null"] }
                }
            }
        }
    })
}

fn meta_auth_token_paths() -> Value {
    json!({
        "/api/v1/openapi.json": {
            "get": {
                "tags": ["Meta"],
                "operationId": "getOpenApi",
                "summary": "Get OpenAPI 3.1 specification",
                "security": [],
                "responses": { "200": { "description": "OpenAPI JSON document" } }
            }
        },
        "/api/v1/auth/config": {
            "get": { "tags": ["Auth"], "operationId": "getAuthConfig", "summary": "List enabled authentication methods", "security": [], "responses": { "200": { "description": "Auth methods" } } }
        },
        "/api/v1/auth/me": {
            "get": { "tags": ["Auth"], "operationId": "getMe", "summary": "Get authenticated principal", "responses": { "200": { "description": "Current principal" } } }
        },
        "/api/v1/auth/login": {
            "post": { "tags": ["Auth"], "operationId": "localLogin", "summary": "Sign in with local username/password", "security": [], "responses": { "200": { "description": "Signed in" } } }
        },
        "/api/v1/auth/logout": {
            "post": { "tags": ["Auth"], "operationId": "logout", "summary": "End session", "responses": { "200": { "description": "Signed out" } } }
        },
        "/api/v1/tokens": {
            "get": {
                "tags": ["Tokens"],
                "operationId": "listTokens",
                "summary": "List personal API tokens",
                "x-required-permissions": ["tokens.manage"],
                "responses": { "200": { "description": "Token list" } }
            },
            "post": {
                "tags": ["Tokens"],
                "operationId": "createToken",
                "summary": "Create a personal API token (session auth only)",
                "x-required-permissions": ["tokens.manage"],
                "requestBody": { "required": true, "content": { "application/json": { "schema": { "$ref": "#/components/schemas/CreateTokenRequest" } } } },
                "responses": { "201": { "description": "Created token and plaintext secret" } }
            }
        },
        "/api/v1/tokens/{id}": {
            "delete": {
                "tags": ["Tokens"],
                "operationId": "revokeToken",
                "summary": "Revoke a personal API token",
                "x-required-permissions": ["tokens.manage"],
                "parameters": [{ "name": "id", "in": "path", "required": true, "schema": { "type": "string", "format": "uuid" } }],
                "responses": { "204": { "description": "Revoked" } }
            }
        }
    })
}

fn invite_paths() -> Value {
    let id =
        json!([{ "name": "id", "in": "path", "required": true, "schema": { "type": "string" } }]);
    json!({
        "/api/v1/invites": {
            "get": { "tags": ["Invites"], "operationId": "listInvites", "summary": "List your open guest invitations", "responses": { "200": { "description": "Invitations" } } },
            "post": { "tags": ["Invites"], "operationId": "createInvite", "summary": "Create an invitation link for guests without an account", "responses": { "201": { "description": "Created invitation" } } }
        },
        "/api/v1/invites/{id}": {
            "get": { "tags": ["Invites"], "operationId": "getInvitation", "summary": "What an invitation link is for", "security": [], "parameters": id, "responses": { "200": { "description": "Invitation" }, "404": { "description": "It has ended" } } },
            "delete": { "tags": ["Invites"], "operationId": "deleteInvite", "summary": "End an invitation and close the sessions of its guests", "parameters": id, "responses": { "204": { "description": "Ended" } } }
        },
        "/api/v1/invites/{id}/join": {
            "post": { "tags": ["Invites"], "operationId": "joinInvite", "summary": "Sign in as a guest", "security": [], "parameters": id, "responses": { "204": { "description": "Signed in" } } }
        }
    })
}

fn user_workspace_paths() -> Value {
    json!({
        "/api/v1/preferences": {
            "get": { "tags": ["Preferences"], "operationId": "getPreferences", "summary": "What the signed-in person chose for themselves", "responses": { "200": { "description": "Preferences" } } },
            "put": { "tags": ["Preferences"], "operationId": "putPreferences", "summary": "Save them", "requestBody": { "required": true, "content": { "application/json": { "schema": { "type": "object", "properties": { "hideControls": { "type": "boolean", "default": false }, "showStats": { "type": "boolean", "default": false } } } } } }, "responses": { "200": { "description": "Preferences" } } }
        },
        "/api/v1/quota": {
            "get": { "tags": ["Quota"], "operationId": "getQuota", "summary": "Get effective user quota and current usage", "x-required-permissions": ["workspaces.read", "quotas.read"], "responses": { "200": { "description": "Quota summary" } } }
        },
        "/api/v1/templates": {
            "get": { "tags": ["Templates"], "operationId": "listTemplates", "summary": "List authorized workspace templates with cluster/GPU availability", "x-required-permissions": ["templates.read"], "responses": { "200": { "description": "Template list" } } }
        },
        "/api/v1/templates/{name}": {
            "get": {
                "tags": ["Templates"],
                "operationId": "getTemplate",
                "summary": "Get a single authorized workspace template",
                "x-required-permissions": ["templates.read"],
                "parameters": [{ "name": "name", "in": "path", "required": true, "schema": { "type": "string" } }],
                "responses": { "200": { "description": "Template details" } }
            }
        },
        "/api/v1/workspaces": {
            "get": { "tags": ["Workspaces"], "operationId": "listWorkspaces", "summary": "List workspaces owned by or shared with the caller", "x-required-permissions": ["workspaces.read"], "responses": { "200": { "description": "Workspace list" } } },
            "post": {
                "tags": ["Workspaces"],
                "operationId": "createWorkspace",
                "summary": "Launch a new workspace or resume a stopped persistent workspace",
                "x-required-permissions": ["workspaces.launch"],
                "requestBody": { "required": true, "content": { "application/json": { "schema": { "$ref": "#/components/schemas/CreateWorkspaceRequest" } } } },
                "responses": { "201": { "description": "Workspace launched or resumed" } }
            }
        },
        "/api/v1/workspaces/{id}": {
            "get": {
                "tags": ["Workspaces"],
                "operationId": "getWorkspace",
                "summary": "Get workspace details and stream URL",
                "x-required-permissions": ["workspaces.read"],
                "parameters": [{ "name": "id", "in": "path", "required": true, "schema": { "type": "string" } }],
                "responses": { "200": { "description": "Workspace detail" } }
            },
            "delete": {
                "tags": ["Workspaces"],
                "operationId": "deleteWorkspace",
                "summary": "Delete an owned workspace and its PVC",
                "x-required-permissions": ["workspaces.launch"],
                "parameters": [{ "name": "id", "in": "path", "required": true, "schema": { "type": "string" } }],
                "responses": { "204": { "description": "Deleted" } }
            }
        },
        "/api/v1/workspaces/{id}/start": {
            "post": { "tags": ["Workspaces"], "operationId": "startWorkspace", "summary": "Start a stopped workspace", "x-required-permissions": ["workspaces.launch"], "requestBody": { "required": false, "content": { "application/json": { "schema": { "type": "object", "properties": { "choice": { "type": "string" } } } } } }, "parameters": [{ "name": "id", "in": "path", "required": true, "schema": { "type": "string" } }], "responses": { "200": { "description": "Started" } } }
        },
        "/api/v1/workspaces/{id}/stop": {
            "post": { "tags": ["Workspaces"], "operationId": "stopWorkspace", "summary": "Stop a running workspace", "x-required-permissions": ["workspaces.launch"], "parameters": [{ "name": "id", "in": "path", "required": true, "schema": { "type": "string" } }], "responses": { "200": { "description": "Stopped" } } }
        },
        "/api/v1/workspaces/{id}/restart": {
            "post": { "tags": ["Workspaces"], "operationId": "restartWorkspace", "summary": "Restart the workspace pod", "x-required-permissions": ["workspaces.launch"], "parameters": [{ "name": "id", "in": "path", "required": true, "schema": { "type": "string" } }], "responses": { "200": { "description": "Restarted" } } }
        },
        "/api/v1/workspaces/{id}/extend": {
            "post": { "tags": ["Workspaces"], "operationId": "extendWorkspace", "summary": "Extend idle shutdown timeout", "x-required-permissions": ["workspaces.launch"], "parameters": [{ "name": "id", "in": "path", "required": true, "schema": { "type": "string" } }], "responses": { "200": { "description": "Extended" } } }
        },
        "/api/v1/workspaces/{id}/reset-pvc": {
            "post": { "tags": ["Workspaces"], "operationId": "resetWorkspacePvc", "summary": "Reset persistent workspace storage PVC", "x-required-permissions": ["workspaces.launch"], "parameters": [{ "name": "id", "in": "path", "required": true, "schema": { "type": "string" } }], "responses": { "200": { "description": "Reset scheduled" } } }
        },
        "/api/v1/workspaces/{id}/logs": {
            "get": {
                "tags": ["Workspaces"],
                "operationId": "getWorkspaceLogs",
                "summary": "Fetch recent workspace container logs",
                "x-required-permissions": ["workspaces.read"],
                "parameters": [
                    { "name": "id", "in": "path", "required": true, "schema": { "type": "string" } },
                    { "name": "tailLines", "in": "query", "schema": { "type": "integer", "default": 200, "minimum": 1, "maximum": 5000 } }
                ],
                "responses": { "200": { "description": "Log text" } }
            }
        },
        "/api/v1/workspaces/{id}/events": {
            "get": {
                "tags": ["Workspaces"],
                "operationId": "streamWorkspaceEvents",
                "summary": "Subscribe to workspace lifecycle Server-Sent Events",
                "x-required-permissions": ["workspaces.read"],
                "parameters": [{ "name": "id", "in": "path", "required": true, "schema": { "type": "string" } }],
                "responses": { "200": { "description": "SSE event stream" } }
            }
        },
        "/api/v1/workspaces/{id}/shares": {
            "get": { "tags": ["Shares"], "operationId": "listWorkspaceShares", "summary": "List share grants on an owned workspace", "x-required-permissions": ["workspaces.read"], "parameters": [{ "name": "id", "in": "path", "required": true, "schema": { "type": "string" } }], "responses": { "200": { "description": "Share list" } } },
            "post": {
                "tags": ["Shares"],
                "operationId": "createWorkspaceShare",
                "summary": "Create a time-limited Viewer or Controller share grant",
                "x-required-permissions": ["workspaces.launch"],
                "parameters": [{ "name": "id", "in": "path", "required": true, "schema": { "type": "string" } }],
                "requestBody": { "required": true, "content": { "application/json": { "schema": { "$ref": "#/components/schemas/CreateShareRequest" } } } },
                "responses": { "201": { "description": "Created share grant" } }
            }
        },
        "/api/v1/workspaces/{id}/shares/{shareId}": {
            "delete": {
                "tags": ["Shares"],
                "operationId": "revokeWorkspaceShare",
                "summary": "Revoke a share grant",
                "x-required-permissions": ["workspaces.launch"],
                "parameters": [
                    { "name": "id", "in": "path", "required": true, "schema": { "type": "string" } },
                    { "name": "shareId", "in": "path", "required": true, "schema": { "type": "string" } }
                ],
                "responses": { "204": { "description": "Revoked" } }
            }
        }
    })
}

fn admin_and_rbac_paths() -> Value {
    json!({
        "/api/v1/admin/workspaces": {
            "get": { "tags": ["Admin"], "operationId": "listAllWorkspaces", "summary": "List all workspaces across all users", "x-required-permissions": ["workspaces.manage"], "responses": { "200": { "description": "All workspaces" } } }
        },
        "/api/v1/admin/workspaces/{id}": {
            "delete": {
                "tags": ["Admin"],
                "operationId": "deleteAnyWorkspace",
                "summary": "Delete any user's workspace",
                "x-required-permissions": ["workspaces.manage"],
                "parameters": [{ "name": "id", "in": "path", "required": true, "schema": { "type": "string" } }],
                "responses": { "204": { "description": "Deleted" } }
            }
        },
        "/api/v1/admin/workspaces/{id}/force-stop": {
            "post": {
                "tags": ["Admin"],
                "operationId": "forceStopWorkspace",
                "summary": "Force-stop any user's workspace",
                "x-required-permissions": ["workspaces.manage"],
                "parameters": [{ "name": "id", "in": "path", "required": true, "schema": { "type": "string" } }],
                "responses": { "200": { "description": "Force-stopped workspace" } }
            }
        },
        "/api/v1/admin/capacity": {
            "get": { "tags": ["Admin"], "operationId": "getClusterCapacity", "summary": "Get CPU, memory, and GPU capacity across nodes", "x-required-permissions": ["capacity.read"], "responses": { "200": { "description": "Cluster capacity" } } }
        },
        "/api/v1/admin/crds/{kind}": {
            "get": {
                "tags": ["CRDs"],
                "operationId": "listCrds",
                "summary": "List Keto CRDs of kind (templates, quotas, network-policies)",
                "x-required-permissions": ["templates.read", "quotas.read", "network_policies.read"],
                "parameters": [{ "name": "kind", "in": "path", "required": true, "schema": { "type": "string", "enum": ["templates", "quotas", "network-policies"] } }],
                "responses": { "200": { "description": "CRD list" } }
            },
            "post": {
                "tags": ["CRDs"],
                "operationId": "createCrd",
                "summary": "Create a Keto CRD from YAML or JSON",
                "x-required-permissions": ["templates.manage", "quotas.manage", "network_policies.manage"],
                "parameters": [{ "name": "kind", "in": "path", "required": true, "schema": { "type": "string", "enum": ["templates", "quotas", "network-policies"] } }],
                "requestBody": { "required": true, "content": { "application/json": { "schema": { "$ref": "#/components/schemas/UpsertCrdRequest" } } } },
                "responses": { "201": { "description": "Created CRD" } }
            }
        },
        "/api/v1/admin/crds/{kind}/{name}": {
            "get": {
                "tags": ["CRDs"],
                "operationId": "getCrd",
                "summary": "Get a single Keto CRD by kind and name",
                "x-required-permissions": ["templates.read", "quotas.read", "network_policies.read"],
                "parameters": [
                    { "name": "kind", "in": "path", "required": true, "schema": { "type": "string", "enum": ["templates", "quotas", "network-policies"] } },
                    { "name": "name", "in": "path", "required": true, "schema": { "type": "string" } }
                ],
                "responses": { "200": { "description": "CRD detail" } }
            },
            "put": {
                "tags": ["CRDs"],
                "operationId": "updateCrd",
                "summary": "Update a Keto CRD by name (blocked if GitOps-managed)",
                "x-required-permissions": ["templates.manage", "quotas.manage", "network_policies.manage"],
                "parameters": [
                    { "name": "kind", "in": "path", "required": true, "schema": { "type": "string", "enum": ["templates", "quotas", "network-policies"] } },
                    { "name": "name", "in": "path", "required": true, "schema": { "type": "string" } }
                ],
                "requestBody": { "required": true, "content": { "application/json": { "schema": { "$ref": "#/components/schemas/UpsertCrdRequest" } } } },
                "responses": { "200": { "description": "Updated CRD" } }
            },
            "delete": {
                "tags": ["CRDs"],
                "operationId": "deleteCrd",
                "summary": "Delete a Keto CRD by name (blocked if GitOps-managed)",
                "x-required-permissions": ["templates.manage", "quotas.manage", "network_policies.manage"],
                "parameters": [
                    { "name": "kind", "in": "path", "required": true, "schema": { "type": "string", "enum": ["templates", "quotas", "network-policies"] } },
                    { "name": "name", "in": "path", "required": true, "schema": { "type": "string" } }
                ],
                "responses": { "204": { "description": "Deleted" } }
            }
        },
        "/api/v1/rbac/permissions": {
            "get": { "tags": ["RBAC"], "operationId": "listRbacPermissions", "summary": "List application permission catalog", "responses": { "200": { "description": "Permission catalog" } } }
        },
        "/api/v1/rbac/groups": {
            "get": { "tags": ["RBAC"], "operationId": "listRbacGroups", "summary": "List RBAC permission groups", "x-required-permissions": ["rbac.read"], "responses": { "200": { "description": "Groups" } } }
        },
        "/api/v1/rbac/groups/{name}": {
            "put": {
                "tags": ["RBAC"],
                "operationId": "upsertRbacGroup",
                "summary": "Create or update an RBAC permission group",
                "x-required-permissions": ["rbac.manage"],
                "parameters": [{ "name": "name", "in": "path", "required": true, "schema": { "type": "string" } }],
                "responses": { "200": { "description": "Updated group" } }
            },
            "delete": {
                "tags": ["RBAC"],
                "operationId": "deleteRbacGroup",
                "summary": "Delete an RBAC permission group",
                "x-required-permissions": ["rbac.manage"],
                "parameters": [{ "name": "name", "in": "path", "required": true, "schema": { "type": "string" } }],
                "responses": { "200": { "description": "Deleted" } }
            }
        }
    })
}

/// Generates the `OpenAPI` 3.1.0 specification for the Keto control-plane API.
#[must_use]
pub fn document(public_url: Option<&str>) -> Value {
    let servers = public_url.filter(|s| !s.trim().is_empty()).map_or_else(
        || vec![json!({ "url": "/" })],
        |u| vec![json!({ "url": u })],
    );

    let mut paths = Map::new();
    extend_object(&mut paths, meta_auth_token_paths());
    extend_object(&mut paths, invite_paths());
    extend_object(&mut paths, user_workspace_paths());
    extend_object(&mut paths, admin_and_rbac_paths());

    json!({
        "openapi": "3.1.0",
        "info": {
            "title": "Keto API",
            "version": env!("CARGO_PKG_VERSION"),
            "description": "Kubernetes-native Selkies workspace platform control plane. Authenticate with session cookies or `Authorization: Bearer kt_...` personal API tokens."
        },
        "servers": servers,
        "security": [{ "bearerAuth": [] }, { "sessionCookie": [] }],
        "components": components_doc(),
        "paths": Value::Object(paths)
    })
}

pub async fn get_openapi(State(state): State<ServerState>) -> Json<Value> {
    let public_url = state
        .config
        .server
        .public_url
        .as_ref()
        .map(ToString::to_string);
    Json(document(public_url.as_deref()))
}
