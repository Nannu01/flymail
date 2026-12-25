//! Sender pictures: cache, one request per address, few at a time
//! (`docs/ARCHITECTURE.md` §4.8). The `flymail-avatar` protocol serves them.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::time::{Duration, Instant};

use flymail_contacts::avatar::{AvatarFetcher, Lookup, brand_domain};
use flymail_core::settings::AvatarSources;
use flymail_store::{Store, StoreError, contacts, mail as repo};
use tokio::sync::Semaphore;

const PARALLEL: usize = 4;
/// After a service did not answer, wait before asking again for the same address.
const RETRY_AFTER: Duration = Duration::from_secs(10 * 60);

#[derive(Debug)]
pub struct AvatarService {
    /// Built on first use, inside the async runtime.
    fetcher: OnceLock<AvatarFetcher>,
    slots: Semaphore,
    /// One lock per key being looked up: many rows of the same sender make one request.
    in_flight: Mutex<HashMap<String, Weak<tokio::sync::Mutex<()>>>>,
    failed: Mutex<HashMap<String, Instant>>,
}

impl AvatarService {
    pub fn new() -> Self {
        Self {
            fetcher: OnceLock::new(),
            slots: Semaphore::new(PARALLEL),
            in_flight: Mutex::default(),
            failed: Mutex::default(),
        }
    }

    /// The WebP picture for an address, or `None` (the UI shows the initials).
    pub async fn get(&self, store: &Store, email: &str) -> Result<Option<Vec<u8>>, StoreError> {
        let address = email.to_owned();
        let (sources, kind, own) = store
            .read(move |c| {
                let settings = flymail_store::settings::load(c)?;
                let own = contacts::photo_of(c, &address)?;
                Ok((
                    settings.privacy.avatars,
                    repo::sender_kind(c, &address)?,
                    own,
                ))
            })
            .await?;
        if !kind.trusted {
            return Ok(None);
        }
        // The picture in the user's contacts comes first, and asks nobody.
        if own.is_some() {
            return Ok(own);
        }
        let email = email.to_lowercase();
        let fetcher = self.fetcher.get_or_init(AvatarFetcher::new);
        if (sources.gravatar || sources.libravatar)
            && let Some(image) = self
                .cached_or(store, format!("email:{email}"), sources, || {
                    fetcher.person(&email, sources, !kind.automated)
                })
                .await?
        {
            return Ok(Some(image));
        }
        if (sources.bimi || sources.favicon)
            && kind.automated
            && let Some(domain) = brand_domain(&email)
        {
            return self
                .cached_or(store, format!("domain:{domain}"), sources, || {
                    fetcher.brand(&domain, sources)
                })
                .await;
        }
        Ok(None)
    }

    /// The enabled services changed: failures of the old ones do not count.
    pub fn forget_failures(&self) {
        if let Ok(mut f) = self.failed.lock() {
            f.clear();
        }
    }

    async fn cached_or<F>(
        &self,
        store: &Store,
        key: String,
        sources: AvatarSources,
        fetch: impl FnOnce() -> F,
    ) -> Result<Option<Vec<u8>>, StoreError>
    where
        F: Future<Output = Lookup>,
    {
        let lock = self.lock_for(&key);
        let _guard = lock.lock().await;
        let k = key.clone();
        let now = repo::now_ms();
        if let Some(hit) = store.read(move |c| repo::cached_avatar(c, &k, now)).await? {
            return Ok(hit);
        }
        if self.recently_failed(&key) {
            return Ok(None);
        }
        let result = {
            let Ok(_slot) = self.slots.acquire().await else {
                return Ok(None);
            };
            fetch().await
        };
        let found = match result {
            Lookup::Found { source, webp } => Some((source, webp)),
            Lookup::None => None,
            Lookup::Unavailable => {
                if let Ok(mut f) = self.failed.lock() {
                    f.insert(key, Instant::now());
                }
                return Ok(None);
            }
        };
        let image = found.as_ref().map(|(_, webp)| webp.clone());
        store
            .write(move |tx| {
                // The user may have changed the sources during the request.
                if flymail_store::settings::load(tx)?.privacy.avatars != sources {
                    return Ok(());
                }
                let found = found.as_ref().map(|(s, w)| (s.as_str(), w.as_slice()));
                repo::save_avatar(tx, &key, found, now)
            })
            .await?;
        Ok(image)
    }

    fn lock_for(&self, key: &str) -> Arc<tokio::sync::Mutex<()>> {
        let Ok(mut map) = self.in_flight.lock() else {
            return Arc::default();
        };
        if let Some(lock) = map.get(key).and_then(Weak::upgrade) {
            return lock;
        }
        map.retain(|_, w| w.strong_count() > 0);
        let lock = Arc::new(tokio::sync::Mutex::new(()));
        map.insert(key.to_owned(), Arc::downgrade(&lock));
        lock
    }

    fn recently_failed(&self, key: &str) -> bool {
        self.failed.lock().is_ok_and(|mut f| {
            f.retain(|_, at| at.elapsed() < RETRY_AFTER);
            f.contains_key(key)
        })
    }
}
