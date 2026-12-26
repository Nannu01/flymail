//! Access to secrets (OAuth tokens, passwords, the database key).
//!
//! The only real implementation is the OS keychain (`flymail-auth`). Secrets never go to the
//! database, to logs or to the frontend: see `docs/SECURITY.md` §2.

use std::fmt;

/// Identifies one secret in the store. Rendered as `<scope>:<kind>`, e.g. `db:key`,
/// `12:oauth-refresh`, `12:imap-password`.
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct SecretKey(String);

impl SecretKey {
    /// The SQLCipher key of the local database.
    #[must_use]
    pub fn database_key() -> Self {
        Self("db:key".to_owned())
    }

    /// GitHub token used to read the releases of the private repository (`docs/SECURITY.md` §7).
    #[must_use]
    pub fn updater_token() -> Self {
        Self("updater:github-token".to_owned())
    }

    /// The OAuth client (ID and secret) of the user's Google Cloud project, shared by every
    /// Google account (`docs/SETUP_GOOGLE.md`).
    #[must_use]
    pub fn google_client() -> Self {
        Self("google:client".to_owned())
    }

    /// What seals the data shared between the user's devices (`docs/SECURITY.md` §2.4).
    #[must_use]
    pub fn devices() -> Self {
        Self("devices:key".to_owned())
    }

    /// The code read from a computer, until the account that holds the data is here.
    #[must_use]
    pub fn pairing() -> Self {
        Self("devices:pairing".to_owned())
    }

    /// The single macOS keychain item that holds every other secret (`docs/SECURITY.md` §2.1).
    #[must_use]
    pub fn vault() -> Self {
        Self("vault".to_owned())
    }

    /// A secret that belongs to an account (e.g. `oauth-refresh`, `imap-password`).
    #[must_use]
    pub fn for_account(account_id: i64, kind: &str) -> Self {
        Self(format!("{account_id}:{kind}"))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for SecretKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // The key name is not secret; the value never passes through this type.
        f.debug_tuple("SecretKey").field(&self.0).finish()
    }
}

#[derive(Debug, thiserror::Error)]
pub enum SecretError {
    #[error("the secret was not found")]
    NotFound,
    #[error("the system keychain is not available: {0}")]
    Unavailable(String),
    #[error("keychain error: {0}")]
    Other(String),
}

/// A place where secrets are kept. Implementations must be safe to share between threads.
pub trait SecretStore: Send + Sync + fmt::Debug {
    fn get(&self, key: &SecretKey) -> Result<Vec<u8>, SecretError>;
    fn set(&self, key: &SecretKey, value: &[u8]) -> Result<(), SecretError>;
    fn delete(&self, key: &SecretKey) -> Result<(), SecretError>;
}
