//! All secrets in one keychain item.
//!
//! macOS asks for the login password whenever a new build of the app reads a keychain item it
//! did not create: with a self-signed certificate the item's partition list names the exact
//! binary (`cdhash:`), so every update means one prompt per item. Keeping every secret in a
//! single item brings that down to one prompt per update, however many accounts there are.
//! See `docs/SECURITY.md` §2.1.

use std::collections::BTreeMap;
use std::sync::Mutex;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as B64;
use flymail_core::{SecretError, SecretKey, SecretStore};
use zeroize::Zeroizing;

const FORMAT_VERSION: u64 = 1;

/// Serialises read-modify-write cycles on the vault within this process. Flymail runs as a
/// single instance, and the vault is only touched from this process.
static LOCK: Mutex<()> = Mutex::new(());

/// A [`SecretStore`] that keeps every secret inside the item [`SecretKey::vault`] of `inner`.
///
/// Secrets saved one item each by earlier versions are moved into the vault the first time
/// they are read.
#[derive(Debug, Clone)]
pub struct VaultStore<S> {
    inner: S,
}

type Entries = BTreeMap<String, Zeroizing<Vec<u8>>>;

impl<S: SecretStore> VaultStore<S> {
    pub fn new(inner: S) -> Self {
        Self { inner }
    }

    fn load(&self) -> Result<Entries, SecretError> {
        let raw = match self.inner.get(&SecretKey::vault()) {
            Ok(raw) => Zeroizing::new(raw),
            Err(SecretError::NotFound) => return Ok(Entries::new()),
            Err(e) => return Err(e),
        };
        decode(&raw)
    }

    fn save(&self, entries: &Entries) -> Result<(), SecretError> {
        self.inner.set(&SecretKey::vault(), &encode(entries))
    }

    /// Removes the item an earlier version kept for `key`. A failure only leaves a stale copy
    /// behind, which the vault shadows, so it is logged and otherwise ignored.
    fn drop_legacy(&self, key: &SecretKey) {
        if let Err(e) = self.inner.delete(key) {
            tracing::warn!(key = key.as_str(), error = %e, "could not remove the old keychain item");
        }
    }
}

impl<S: SecretStore> SecretStore for VaultStore<S> {
    fn get(&self, key: &SecretKey) -> Result<Vec<u8>, SecretError> {
        let _guard = LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut entries = self.load()?;
        if let Some(value) = entries.get(key.as_str()) {
            return Ok(value.to_vec());
        }
        let value = self.inner.get(key)?;
        entries.insert(key.as_str().to_owned(), Zeroizing::new(value.clone()));
        self.save(&entries)?;
        self.drop_legacy(key);
        tracing::info!(key = key.as_str(), "moved a secret into the keychain vault");
        Ok(value)
    }

    fn set(&self, key: &SecretKey, value: &[u8]) -> Result<(), SecretError> {
        let _guard = LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut entries = self.load()?;
        entries.insert(key.as_str().to_owned(), Zeroizing::new(value.to_vec()));
        self.save(&entries)?;
        self.drop_legacy(key);
        Ok(())
    }

    fn delete(&self, key: &SecretKey) -> Result<(), SecretError> {
        let _guard = LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut entries = self.load()?;
        if entries.remove(key.as_str()).is_some() {
            self.save(&entries)?;
        }
        self.inner.delete(key)
    }
}

fn encode(entries: &Entries) -> Zeroizing<Vec<u8>> {
    let map: serde_json::Map<String, serde_json::Value> = entries
        .iter()
        .map(|(k, v)| {
            (
                k.clone(),
                serde_json::Value::String(B64.encode(v.as_slice())),
            )
        })
        .collect();
    let doc = serde_json::json!({ "version": FORMAT_VERSION, "entries": map });
    Zeroizing::new(doc.to_string().into_bytes())
}

/// A vault that cannot be read is an error, never an empty vault: saving over it would lose
/// every secret.
fn decode(raw: &[u8]) -> Result<Entries, SecretError> {
    let bad = |why: &str| SecretError::Other(format!("the keychain vault is unreadable: {why}"));
    let doc: serde_json::Value = serde_json::from_slice(raw).map_err(|_| bad("not JSON"))?;
    if doc.get("version").and_then(serde_json::Value::as_u64) != Some(FORMAT_VERSION) {
        return Err(bad("unknown format version"));
    }
    let map = doc
        .get("entries")
        .and_then(serde_json::Value::as_object)
        .ok_or_else(|| bad("no entries"))?;
    map.iter()
        .map(|(k, v)| {
            let text = v.as_str().ok_or_else(|| bad("entry is not a string"))?;
            let value = B64.decode(text).map_err(|_| bad("entry is not base64"))?;
            Ok((k.clone(), Zeroizing::new(value)))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::sync::{Arc, Mutex};

    use super::*;

    #[derive(Debug, Default, Clone)]
    struct Memory(Arc<Mutex<HashMap<String, Vec<u8>>>>);

    impl Memory {
        fn keys(&self) -> Vec<String> {
            let mut keys: Vec<_> = self.0.lock().unwrap().keys().cloned().collect();
            keys.sort();
            keys
        }
    }

    impl SecretStore for Memory {
        fn get(&self, key: &SecretKey) -> Result<Vec<u8>, SecretError> {
            self.0
                .lock()
                .unwrap()
                .get(key.as_str())
                .cloned()
                .ok_or(SecretError::NotFound)
        }
        fn set(&self, key: &SecretKey, value: &[u8]) -> Result<(), SecretError> {
            self.0
                .lock()
                .unwrap()
                .insert(key.as_str().to_owned(), value.to_vec());
            Ok(())
        }
        fn delete(&self, key: &SecretKey) -> Result<(), SecretError> {
            self.0.lock().unwrap().remove(key.as_str());
            Ok(())
        }
    }

    #[test]
    fn keeps_everything_in_one_item() {
        let memory = Memory::default();
        let vault = VaultStore::new(memory.clone());
        vault.set(&SecretKey::database_key(), b"db").unwrap();
        vault
            .set(&SecretKey::for_account(3, "oauth-refresh"), &[0, 255, 7])
            .unwrap();
        assert_eq!(memory.keys(), ["vault"]);
        assert_eq!(vault.get(&SecretKey::database_key()).unwrap(), b"db");
        assert_eq!(
            vault
                .get(&SecretKey::for_account(3, "oauth-refresh"))
                .unwrap(),
            [0, 255, 7]
        );

        vault.delete(&SecretKey::database_key()).unwrap();
        assert!(matches!(
            vault.get(&SecretKey::database_key()),
            Err(SecretError::NotFound)
        ));
        assert_eq!(
            vault
                .get(&SecretKey::for_account(3, "oauth-refresh"))
                .unwrap(),
            [0, 255, 7]
        );
    }

    #[test]
    fn moves_old_items_into_the_vault() {
        let memory = Memory::default();
        memory.set(&SecretKey::database_key(), b"old-db").unwrap();
        memory
            .set(&SecretKey::updater_token(), b"old-token")
            .unwrap();
        let vault = VaultStore::new(memory.clone());

        assert_eq!(vault.get(&SecretKey::database_key()).unwrap(), b"old-db");
        assert_eq!(memory.keys(), ["updater:github-token", "vault"]);
        vault
            .set(&SecretKey::updater_token(), b"new-token")
            .unwrap();
        assert_eq!(memory.keys(), ["vault"]);
        assert_eq!(
            vault.get(&SecretKey::updater_token()).unwrap(),
            b"new-token"
        );
        assert_eq!(vault.get(&SecretKey::database_key()).unwrap(), b"old-db");
    }

    #[test]
    fn never_overwrites_an_unreadable_vault() {
        let memory = Memory::default();
        memory.set(&SecretKey::vault(), b"garbage").unwrap();
        let vault = VaultStore::new(memory.clone());
        assert!(matches!(
            vault.set(&SecretKey::database_key(), b"x"),
            Err(SecretError::Other(_))
        ));
        assert_eq!(memory.get(&SecretKey::vault()).unwrap(), b"garbage");
    }

    #[test]
    fn concurrent_writers_lose_nothing() {
        let memory = Memory::default();
        let handles: Vec<_> = (0..16)
            .map(|i| {
                let vault = VaultStore::new(memory.clone());
                std::thread::spawn(move || {
                    vault
                        .set(
                            &SecretKey::for_account(i, "imap-password"),
                            &[u8::try_from(i).unwrap()],
                        )
                        .unwrap();
                })
            })
            .collect();
        for handle in handles {
            handle.join().unwrap();
        }
        let vault = VaultStore::new(memory);
        for i in 0..16 {
            let value = vault
                .get(&SecretKey::for_account(i, "imap-password"))
                .unwrap();
            assert_eq!(value, [u8::try_from(i).unwrap()]);
        }
    }
}
