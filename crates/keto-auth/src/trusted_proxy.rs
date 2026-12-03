use std::net::IpAddr;

use axum::http::HeaderMap;
use ipnet::IpNet;
use subtle::ConstantTimeEq;

use crate::config::TrustedProxyConfig;
use crate::principal::{AuthError, Principal};

/// Authenticates requests forwarded by an Authentik Proxy Outpost or trusted reverse proxy.
#[derive(Debug, Clone)]
pub struct TrustedProxyAuthenticator {
    config: TrustedProxyConfig,
    trusted_nets: Vec<IpNet>,
}

impl TrustedProxyAuthenticator {
    /// Builds a [`TrustedProxyAuthenticator`], validating all configured CIDRs and secret settings.
    pub fn new(config: TrustedProxyConfig) -> Result<Self, AuthError> {
        let mut trusted_nets = Vec::with_capacity(config.trusted_cidrs.len());
        for cidr in &config.trusted_cidrs {
            let parsed = cidr.parse::<IpNet>().map_err(|e| {
                AuthError::InvalidConfiguration(format!("invalid trusted CIDR '{cidr}': {e}"))
            })?;
            trusted_nets.push(parsed);
        }

        if config.shared_secret_header.is_some() != config.shared_secret_value.is_some() {
            return Err(AuthError::InvalidConfiguration(
                "sharedSecretHeader and sharedSecretValue must both be configured together"
                    .to_string(),
            ));
        }

        Ok(Self {
            config,
            trusted_nets,
        })
    }

    /// Extracts and validates the authenticated [`Principal`] from peer IP and request headers.
    pub fn authenticate(
        &self,
        peer_ip: Option<IpAddr>,
        headers: &HeaderMap,
        admin_groups: &[String],
    ) -> Result<Principal, AuthError> {
        if self.trusted_nets.is_empty() {
            return Err(AuthError::Unauthenticated(
                "trusted proxy authentication rejected: no trustedProxies CIDRs configured"
                    .to_string(),
            ));
        }

        let ip = peer_ip.ok_or_else(|| {
            AuthError::Unauthenticated("missing client peer IP for trusted proxy check".to_string())
        })?;
        let normalized_ip = normalize_ip(ip);

        let is_trusted_peer = self
            .trusted_nets
            .iter()
            .any(|net| net.contains(&ip) || net.contains(&normalized_ip));
        if !is_trusted_peer {
            return Err(AuthError::Unauthenticated(format!(
                "peer IP {ip} is not within configured trustedCidrs"
            )));
        }

        if let (Some(header_name), Some(expected_secret)) = (
            self.config.shared_secret_header.as_deref(),
            self.config.shared_secret_value.as_deref(),
        ) {
            let provided = header_str(headers, header_name).ok_or_else(|| {
                AuthError::Unauthenticated("missing trusted proxy shared secret header".to_string())
            })?;
            let matches: bool = provided.as_bytes().ct_eq(expected_secret.as_bytes()).into();
            if !matches {
                return Err(AuthError::Unauthenticated(
                    "invalid trusted proxy shared secret".to_string(),
                ));
            }
        }

        let username = header_str(headers, &self.config.username_header)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| {
                AuthError::Unauthenticated(format!(
                    "missing identity header '{}'",
                    self.config.username_header
                ))
            })?
            .to_string();

        let uid = header_str(headers, &self.config.uid_header)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string)
            .unwrap_or_else(|| username.clone());

        let email = header_str(headers, &self.config.email_header)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string);

        let groups = header_str(headers, &self.config.groups_header)
            .map(|raw| {
                raw.split(&self.config.groups_separator)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(ToString::to_string)
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();

        let is_admin = groups.iter().any(|g| admin_groups.iter().any(|ag| ag == g));

        Ok(Principal {
            uid,
            username,
            email,
            groups,
            is_admin,
        })
    }
}

fn normalize_ip(ip: IpAddr) -> IpAddr {
    match ip {
        IpAddr::V6(v6) => v6.to_ipv4_mapped().map_or(IpAddr::V6(v6), IpAddr::V4),
        IpAddr::V4(v4) => IpAddr::V4(v4),
    }
}

fn header_str<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    headers
        .get(name)
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
}
