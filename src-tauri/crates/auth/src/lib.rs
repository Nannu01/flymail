//! Authentication: the OS keychain and Google OAuth2 (PKCE on a loopback redirect).

pub mod api;
pub mod google;
#[cfg(not(target_os = "android"))]
pub mod keychain;
#[cfg(target_os = "android")]
#[path = "keystore.rs"]
pub mod keychain;
pub mod vault;

pub use keychain::{KeychainStore, SERVICE};
pub use vault::VaultStore;

/// The secret store the app uses. On macOS every secret lives in one keychain item, so an
/// update asks for the password once (`docs/SECURITY.md` §2.1). Windows has no such prompt
/// and a 2.5 KB limit per credential, so there each secret keeps its own item.
#[cfg(target_os = "macos")]
pub type SystemStore = VaultStore<KeychainStore>;
#[cfg(not(target_os = "macos"))]
pub type SystemStore = KeychainStore;

/// The system secret store under `service`.
#[must_use]
pub fn system_store(service: &str) -> SystemStore {
    #[cfg(target_os = "macos")]
    {
        VaultStore::new(KeychainStore::with_service(service))
    }
    #[cfg(not(target_os = "macos"))]
    {
        KeychainStore::with_service(service)
    }
}
