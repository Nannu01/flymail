//! DNS questions beyond "which address": mail exchangers, services, logos.

use hickory_resolver::TokioResolver;

/// A resolver with the DNS servers of the system. `None` if they cannot be read.
#[must_use]
pub fn resolver() -> Option<TokioResolver> {
    builder()?
        .build()
        .inspect_err(|e| tracing::warn!(error = %e, "no DNS resolver"))
        .ok()
}

type Builder =
    hickory_resolver::ResolverBuilder<hickory_resolver::net::runtime::TokioRuntimeProvider>;

#[cfg(not(target_os = "android"))]
fn builder() -> Option<Builder> {
    TokioResolver::builder_tokio()
        .inspect_err(|e| tracing::warn!(error = %e, "no DNS configuration"))
        .ok()
}

/// Android has no configuration file: the network in use knows its servers.
#[cfg(target_os = "android")]
fn builder() -> Option<Builder> {
    use hickory_resolver::config::{NameServerConfig, ResolverConfig};
    use std::net::IpAddr;

    let servers: Vec<String> = flymail_android::call("dns", &())
        .inspect_err(|e| tracing::warn!(error = %e, "no DNS configuration"))
        .ok()?;
    let servers: Vec<NameServerConfig> = servers
        .iter()
        .filter_map(|s| s.parse::<IpAddr>().ok())
        .map(NameServerConfig::udp_and_tcp)
        .collect();
    if servers.is_empty() {
        return None;
    }
    let config = ResolverConfig::from_parts(None, Vec::new(), servers);
    Some(TokioResolver::builder_with_config(
        config,
        hickory_resolver::net::runtime::TokioRuntimeProvider::default(),
    ))
}
