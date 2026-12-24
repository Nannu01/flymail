//! Transport: the shared HTTPS client and TLS connections with modern settings (rustls);
//! legacy (OpenSSL) TLS and connection diagnostics come in phase 4 (`docs/ROADMAP.md`).

mod tls;
mod untrusted;

use std::time::Duration;

pub use tls::{TlsStream, connect_tls};
pub use untrusted::{Fetched, Untrusted, is_public};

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

/// The HTTPS client for Google and the other web APIs: rustls with the system trust store,
/// TLS 1.2+, sane timeouts. Redirects to another host drop the `Authorization` header
/// (reqwest's default policy), so a token never leaves the host it was meant for.
#[must_use]
pub fn http_client() -> reqwest::Client {
    ensure_crypto_provider();
    reqwest::Client::builder()
        .user_agent(concat!("Flymail/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(Duration::from_secs(15))
        .timeout(Duration::from_secs(120))
        .build()
        .expect("the HTTP client configuration is static and valid")
}
