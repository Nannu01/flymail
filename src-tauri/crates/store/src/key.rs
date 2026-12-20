//! The SQLCipher key: 32 random bytes kept in the OS keychain (`docs/SECURITY.md` §2).

use std::fmt;
use std::path::Path;

use flymail_core::{SecretError, SecretKey, SecretStore};
use zeroize::Zeroizing;

use crate::StoreError;

/// A raw 256-bit database key. Zeroed on drop and never printed.
pub struct DbKey(Zeroizing<[u8; 32]>);

impl DbKey {
    pub fn generate() -> Result<Self, StoreError> {
        let mut bytes = Zeroizing::new([0u8; 32]);
        getrandom::fill(bytes.as_mut()).map_err(|e| StoreError::Random(e.to_string()))?;
        Ok(Self(bytes))
    }

    #[must_use]
    pub fn from_bytes(bytes: [u8; 32]) -> Self {
        Self(Zeroizing::new(bytes))
    }

    /// The `PRAGMA key` argument in SQLCipher's raw-key form: `x'<64 hex digits>'`.
    /// A raw key skips PBKDF2, so opening the database is instant.
    pub(crate) fn pragma_value(&self) -> Zeroizing<String> {
        use std::fmt::Write as _;
        let mut s = Zeroizing::new(String::with_capacity(67));
        s.push_str("x'");
        for b in self.0.iter() {
            let _ = write!(s, "{b:02x}");
        }
        s.push('\'');
        s
    }
}

impl fmt::Debug for DbKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("DbKey(<redacted>)")
    }
}

/// How the key was obtained, so the app can log it and explain problems to the user.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyStatus {
    Existing,
    Created,
}

/// Returns the database key, creating it on first run.
///
/// If the database file exists but the keychain has no key (e.g. the keychain was reset),
/// this returns [`StoreError::KeyMissing`] instead of silently creating a new key: the app
/// must explain that the local cache cannot be read and offer to rebuild it.
pub fn provision_key(
    secrets: &dyn SecretStore,
    db_path: &Path,
) -> Result<(DbKey, KeyStatus), StoreError> {
    let id = SecretKey::database_key();
    match secrets.get(&id) {
        Ok(bytes) => {
            let arr: [u8; 32] = bytes
                .as_slice()
                .try_into()
                .map_err(|_| StoreError::WrongKey)?;
            Ok((DbKey::from_bytes(arr), KeyStatus::Existing))
        }
        Err(SecretError::NotFound) if db_path.exists() => Err(StoreError::KeyMissing),
        Err(SecretError::NotFound) => {
            let key = DbKey::generate()?;
            secrets.set(&id, key.0.as_ref())?;
            Ok((key, KeyStatus::Created))
        }
        Err(e) => Err(e.into()),
    }
}
