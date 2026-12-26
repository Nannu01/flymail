//! One type for the sync of any account: the app does not care which protocol is behind it.

use std::collections::HashMap;
use std::time::Duration;

use flymail_store::Store;
use tokio::sync::Notify;

use crate::gmail::GmailSync;
use crate::imap::sync::ImapSync;
use crate::sync::{Drained, SyncError};

/// While the window is in use, so that changes made elsewhere (drafts above all) show up within
/// seconds. A poll without news costs 2 quota units out of 6000 per minute.
const GMAIL_ACTIVE: Duration = Duration::from_secs(8);
const GMAIL_IDLE: Duration = Duration::from_secs(60);

#[derive(Debug, Clone)]
pub enum Provider {
    Gmail(Box<GmailSync>),
    Imap(ImapSync),
}

impl Provider {
    #[must_use]
    pub fn account(&self) -> i64 {
        match self {
            Self::Gmail(g) => g.account,
            Self::Imap(i) => i.account(),
        }
    }

    #[must_use]
    pub fn store(&self) -> &Store {
        match self {
            Self::Gmail(g) => &g.store,
            Self::Imap(i) => i.store(),
        }
    }

    /// The same sync for something the user is waiting for.
    #[must_use]
    pub fn interactive(&self) -> Self {
        match self {
            Self::Gmail(g) => Self::Gmail(Box::new(g.interactive())),
            Self::Imap(i) => Self::Imap(i.clone()),
        }
    }

    pub async fn run_once(&self) -> Result<bool, SyncError> {
        match self {
            Self::Gmail(g) => g.run_once().await,
            Self::Imap(i) => i.run_once().await,
        }
    }

    /// Waits for the next look at the server, or for `wake`.
    pub async fn wait(&self, active: bool, wake: &Notify) {
        match self {
            Self::Gmail(_) => {
                let delay = if active { GMAIL_ACTIVE } else { GMAIL_IDLE };
                tokio::select! {
                    () = wake.notified() => {}
                    () = tokio::time::sleep(delay) => {}
                }
            }
            Self::Imap(i) => i.wait(i.poll_every(active), wake).await,
        }
    }

    /// `avoid_imap` matters to Gmail only, which has another way.
    pub async fn backfill(&self, avoid_imap: bool) -> Result<(), SyncError> {
        match self {
            Self::Gmail(g) => g.backfill(avoid_imap).await,
            Self::Imap(i) => i.backfill().await,
        }
    }

    pub async fn drain(&self) -> Result<Drained, SyncError> {
        match self {
            Self::Gmail(g) => g.drain().await,
            Self::Imap(i) => i.drain().await,
        }
    }

    pub async fn prefetch_bodies(&self, limit: u32) -> Result<(), SyncError> {
        match self {
            Self::Gmail(g) => g.prefetch_bodies(limit).await,
            Self::Imap(i) => i.prefetch_bodies(limit).await,
        }
    }

    pub async fn load_body(&self, message: i64) -> Result<(), SyncError> {
        match self {
            Self::Gmail(g) => g.load_body(message).await,
            Self::Imap(i) => i.load_body(message).await,
        }
    }

    pub async fn attachment_bytes(
        &self,
        message: i64,
        part_id: &str,
        remote: Option<&str>,
    ) -> Result<Vec<u8>, SyncError> {
        match self {
            Self::Gmail(g) => g.attachment_bytes(message, part_id, remote).await,
            Self::Imap(i) => i.attachment_bytes(message, part_id).await,
        }
    }

    pub async fn open_draft_message(&self, message: i64) -> Result<i64, SyncError> {
        match self {
            Self::Gmail(g) => g.open_draft_message(message).await,
            Self::Imap(i) => i.open_draft_message(message).await,
        }
    }
}

impl crate::devices::Shelf for Provider {
    async fn list(&self) -> Result<Vec<String>, SyncError> {
        match self {
            Self::Gmail(g) => g.list().await,
            Self::Imap(i) => i.list().await,
        }
    }

    async fn names(&self, ids: &[String]) -> Result<HashMap<String, String>, SyncError> {
        match self {
            Self::Gmail(g) => g.names(ids).await,
            Self::Imap(i) => i.names(ids).await,
        }
    }

    async fn read(&self, id: &str) -> Result<Option<Vec<u8>>, SyncError> {
        match self {
            Self::Gmail(g) => g.read(id).await,
            Self::Imap(i) => i.read(id).await,
        }
    }

    async fn add(&self, mime: &[u8]) -> Result<(), SyncError> {
        match self {
            Self::Gmail(g) => g.add(mime).await,
            Self::Imap(i) => i.add(mime).await,
        }
    }

    async fn remove(&self, ids: &[String]) -> Result<(), SyncError> {
        match self {
            Self::Gmail(g) => g.remove(ids).await,
            Self::Imap(i) => i.remove(ids).await,
        }
    }
}
