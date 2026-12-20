//! [`SecretStore`] backed by the OS keychain (macOS Keychain, Windows Credential Manager).

use flymail_core::{SecretError, SecretKey, SecretStore};

/// Keychain service name for every Flymail secret.
pub const SERVICE: &str = "dev.flymail.desktop";

/// Secrets in the system keychain, under the service [`SERVICE`].
#[derive(Debug, Clone)]
pub struct KeychainStore {
    service: String,
}

impl KeychainStore {
    #[must_use]
    pub fn new() -> Self {
        Self::with_service(SERVICE)
    }

    /// A store under a different service name: used by tests so they never touch real secrets.
    #[must_use]
    pub fn with_service(service: &str) -> Self {
        Self {
            service: service.to_owned(),
        }
    }

    fn entry(&self, key: &SecretKey) -> Result<keyring::Entry, SecretError> {
        keyring::Entry::new(&self.service, key.as_str()).map_err(map_err)
    }
}

impl Default for KeychainStore {
    fn default() -> Self {
        Self::new()
    }
}

impl SecretStore for KeychainStore {
    fn get(&self, key: &SecretKey) -> Result<Vec<u8>, SecretError> {
        self.entry(key)?.get_secret().map_err(map_err)
    }

    fn set(&self, key: &SecretKey, value: &[u8]) -> Result<(), SecretError> {
        self.entry(key)?.set_secret(value).map_err(map_err)
    }

    fn delete(&self, key: &SecretKey) -> Result<(), SecretError> {
        match self.entry(key)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(map_err(e)),
        }
    }
}

fn map_err(e: keyring::Error) -> SecretError {
    match e {
        keyring::Error::NoEntry => SecretError::NotFound,
        keyring::Error::NoDefaultStore | keyring::Error::NoStorageAccess(_) => {
            SecretError::Unavailable(e.to_string())
        }
        other => SecretError::Other(other.to_string()),
    }
}
