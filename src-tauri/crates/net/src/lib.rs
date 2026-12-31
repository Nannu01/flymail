//! Transport: the shared HTTPS client, and connections to mail servers over modern TLS (rustls)
//! or, for the accounts that ask for it, legacy TLS (OpenSSL), with a diagnostic report.

pub mod dav;
mod names;
mod probe;
mod tls;
mod untrusted;

use std::time::Duration;

pub use names::resolver;
pub use probe::{Attempt, ProbeResult, Weakness, probe};
pub use tls::{BoxStream, ConnectError, Connection, Stream, connect, open_tcp};
pub use untrusted::{Fetched, Posted, Untrusted, is_public};

/// Installs the `ring` rustls provider once per process. reqwest is built without a default
/// provider so that the whole app uses the same one.
/// The updater plugin installs `ring` the same way; whichever runs first wins.
#[allow(
    deprecated,
    reason = "ring lacks post-quantum key exchange; aws-lc-rs would need CMake and NASM on \
              Windows. Classic ECDHE is what Google and GitHub negotiate"
)]
pub fn ensure_crypto_provider() {
    if rustls::crypto::CryptoProvider::get_default().is_none() {
        let _ = rustls::crypto::ring::default_provider().install_default();
    }
}

/// What every HTTPS client starts from: our TLS provider and the roots to trust.
pub fn client_builder() -> reqwest::ClientBuilder {
    ensure_crypto_provider();
    let builder = reqwest::Client::builder();
    #[cfg(target_os = "android")]
    let builder = builder.tls_certs_only(
        webpki_root_certs::TLS_SERVER_ROOT_CERTS
            .iter()
            .filter_map(|c| reqwest::Certificate::from_der(c).ok()),
    );
    builder
}

/// The HTTPS client for Google and the other web APIs: rustls with the system trust store,
/// TLS 1.2+, sane timeouts. Redirects to another host drop the `Authorization` header
/// (reqwest's default policy), so a token never leaves the host it was meant for.
#[must_use]
pub fn http_client() -> reqwest::Client {
    client_builder()
        .user_agent(concat!("Flymail/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(Duration::from_secs(15))
        .timeout(Duration::from_secs(120))
        .build()
        .expect("the HTTP client configuration is static and valid")
}
