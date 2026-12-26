//! [`SecretStore`] on Android: each secret is encrypted by a key that never leaves the
//! Android Keystore, and kept in the app's private storage (`Secrets.kt`).

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use flymail_core::{SecretError, SecretKey, SecretStore};
use serde::Serialize;
use zeroize::Zeroizing;

/// The same name as on the other systems, for the same [`SecretKey`]s.
pub const SERVICE: &str = "dev.flymail.desktop";

/// Secrets under the service [`SERVICE`].
#[derive(Debug, Clone)]
pub struct KeychainStore {
    service: String,
}

#[derive(Serialize)]
struct Ask<'a> {
    name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    value: Option<&'a str>,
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

    fn ask<'a>(&self, key: &SecretKey, value: Option<&'a str>) -> Ask<'a> {
        Ask {
            name: format!("{}/{}", self.service, key.as_str()),
            value,
        }
    }
}

impl Default for KeychainStore {
    fn default() -> Self {
        Self::new()
    }
}

fn unavailable(e: flymail_android::HostError) -> SecretError {
    SecretError::Unavailable(e.0)
}

impl SecretStore for KeychainStore {
    fn get(&self, key: &SecretKey) -> Result<Vec<u8>, SecretError> {
        let found: Option<Zeroizing<String>> =
            flymail_android::call::<Option<String>>("secret.get", &self.ask(key, None))
                .map_err(unavailable)?
                .map(Zeroizing::new);
        let found = found.ok_or(SecretError::NotFound)?;
        BASE64
            .decode(found.as_bytes())
            .map_err(|e| SecretError::Other(e.to_string()))
    }

    fn set(&self, key: &SecretKey, value: &[u8]) -> Result<(), SecretError> {
        let value = Zeroizing::new(BASE64.encode(value));
        flymail_android::call("secret.set", &self.ask(key, Some(&value))).map_err(unavailable)
    }

    fn delete(&self, key: &SecretKey) -> Result<(), SecretError> {
        flymail_android::call("secret.delete", &self.ask(key, None)).map_err(unavailable)
    }
}
