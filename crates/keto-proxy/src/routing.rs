use axum::http::{HeaderMap, Uri};
use keto_core::is_valid_dns_label;

use keto_core::ProxyRoutingMode;

/// Target workspace and normalized upstream path extracted from an incoming proxy request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RouteTarget {
    /// Request targets a workspace stream.
    Workspace {
        workspace_id: String,
        upstream_path_and_query: String,
        matched_mode: MatchedRoutingMode,
    },
    /// Path `/s/<workspace_id>` missing trailing slash; client should be redirected to `/s/<workspace_id>/`.
    RedirectToTrailingSlash { location: String },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MatchedRoutingMode {
    Subdomain,
    Path,
}

/// Extracts workspace ID and upstream path from request Host header and URI according to `mode`.
pub fn extract_target(
    mode: ProxyRoutingMode,
    stream_base_domain: &str,
    headers: &HeaderMap,
    uri: &Uri,
) -> Option<RouteTarget> {
    let host = extract_host(headers);
    let path_and_query = uri
        .path_and_query()
        .map_or(uri.path(), axum::http::uri::PathAndQuery::as_str);

    if matches!(mode, ProxyRoutingMode::Subdomain | ProxyRoutingMode::Both)
        && let Some(host_name) = host
        && let Some(ws_id) = match_subdomain_host(host_name, stream_base_domain)
    {
        let normalized = if path_and_query.is_empty() {
            "/".to_string()
        } else {
            path_and_query.to_string()
        };
        return Some(RouteTarget::Workspace {
            workspace_id: ws_id,
            upstream_path_and_query: normalized,
            matched_mode: MatchedRoutingMode::Subdomain,
        });
    }

    if matches!(mode, ProxyRoutingMode::Path | ProxyRoutingMode::Both) {
        let path = uri.path();
        if let Some(rest) = path.strip_prefix("/s/") {
            if rest.is_empty() {
                return None;
            }
            if !rest.contains('/') {
                if !is_valid_dns_label(rest) {
                    return None;
                }
                let mut location = format!("/s/{rest}/");
                if let Some(q) = uri.query() {
                    location.push('?');
                    location.push_str(q);
                }
                return Some(RouteTarget::RedirectToTrailingSlash { location });
            }
            if let Some((ws_id, _tail)) = rest.split_once('/') {
                if !is_valid_dns_label(ws_id) {
                    return None;
                }
                // The operator starts path-routed pods with SUBFOLDER=/s/<id>/, so Selkies
                // serves its client (and builds its WebSocket URL) under that prefix. Forward
                // the path unchanged; stripping it made every request upstream a 404.
                let upstream = path_and_query.to_string();
                return Some(RouteTarget::Workspace {
                    workspace_id: ws_id.to_string(),
                    upstream_path_and_query: upstream,
                    matched_mode: MatchedRoutingMode::Path,
                });
            }
        }
    }

    None
}

fn extract_host(headers: &HeaderMap) -> Option<&str> {
    let raw = headers
        .get(axum::http::header::HOST)
        .and_then(|v| v.to_str().ok())
        .map(str::trim)?;
    if raw.is_empty() {
        return None;
    }
    // Strip optional :port (IPv4/hostname; ignore IPv6 literals for subdomain matching)
    if raw.starts_with('[') {
        return None;
    }
    Some(raw.split(':').next().unwrap_or(raw))
}

fn match_subdomain_host(host: &str, base_domain: &str) -> Option<String> {
    let host_lower = host.trim_end_matches('.').to_ascii_lowercase();
    let base_lower = base_domain
        .trim()
        .trim_start_matches('.')
        .trim_end_matches('.')
        .to_ascii_lowercase();
    if base_lower.is_empty() {
        return None;
    }
    let suffix = format!(".{base_lower}");
    let label = host_lower.strip_suffix(&suffix)?;
    if label.contains('.') || !is_valid_dns_label(label) {
        return None;
    }
    Some(label.to_string())
}

/// Extracts an optional share token from `?share=...` query parameter, `X-Keto-Share` header, or cookie.
#[must_use]
pub fn extract_share_token(headers: &HeaderMap, uri: &Uri, workspace_id: &str) -> Option<String> {
    if let Some(q) = uri.query() {
        for pair in q.split('&') {
            if let Some((k, v)) = pair.split_once('=')
                && k == "share"
                && !v.trim().is_empty()
            {
                return Some(v.trim().to_string());
            }
        }
    }

    if let Some(val) = headers
        .get("X-Keto-Share")
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return Some(val.to_string());
    }

    for cookie_hdr in headers
        .get_all(axum::http::header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
    {
        let cookie_name = format!("keto_share_{workspace_id}");
        for part in cookie_hdr.split(';') {
            if let Some((k, v)) = part.trim().split_once('=')
                && k.trim() == cookie_name
                && !v.trim().is_empty()
            {
                return Some(v.trim().to_string());
            }
        }
    }

    None
}

/// Removes `share=...` query parameters before forwarding a URI upstream.
#[must_use]
pub fn strip_share_query_param(path_and_query: &str) -> String {
    let Some((path, query)) = path_and_query.split_once('?') else {
        return path_and_query.to_string();
    };
    let kept: Vec<&str> = query
        .split('&')
        .filter(|kv| !kv.is_empty() && !kv.starts_with("share=") && *kv != "share")
        .collect();
    if kept.is_empty() {
        path.to_string()
    } else {
        format!("{path}?{}", kept.join("&"))
    }
}
