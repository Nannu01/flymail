//! What every mail provider shares: errors, events, progress.

use std::sync::Arc;

use flymail_store::StoreError;
use serde::{Deserialize, Serialize};

use crate::gmail::api::GmailError;
use crate::imap::ImapError;
use crate::smtp::SmtpError;

#[derive(Debug, thiserror::Error)]
pub enum SyncError {
    #[error(transparent)]
    Gmail(#[from] GmailError),
    #[error(transparent)]
    Store(#[from] StoreError),
    #[error(transparent)]
    Imap(#[from] ImapError),
    #[error(transparent)]
    Smtp(#[from] SmtpError),
    #[error("{0}")]
    Other(String),
}

impl SyncError {
    #[must_use]
    pub fn needs_reconnect(&self) -> bool {
        matches!(
            self,
            Self::Gmail(
                GmailError::MissingScope
                    | GmailError::Auth(
                        flymail_auth::google::AuthError::InvalidGrant
                            | flymail_auth::google::AuthError::InvalidClient
                    )
            ) | Self::Imap(ImapError::Auth(_))
        )
    }

    #[must_use]
    pub fn is_transient(&self) -> bool {
        match self {
            Self::Gmail(e) => e.is_transient(),
            Self::Imap(e) => e.is_transient(),
            Self::Smtp(e) => e.is_transient(),
            _ => false,
        }
    }
}

/// How far the backfill is.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Stage {
    #[default]
    Headers,
    Bodies,
    Done,
}

/// What the sync tells the app.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SyncEvent {
    /// The backfill goes on.
    Progress {
        account: i64,
        stage: Stage,
        done: u64,
        total: u64,
    },
    /// The backfill stopped: finished, or interrupted by an error.
    Idle { account: i64 },
    /// Cached mail changed: lists should reload.
    Changed { account: i64 },
    /// Another device of the user may have something to say.
    Devices { account: i64 },
    /// Drafts changed (sent, saved on Gmail, edited on another device).
    Drafts { account: i64 },
    /// A message left.
    Sent { account: i64, draft: i64 },
    /// The server refused a change for good: it was undone here. `draft` is the message that
    /// could not be sent, if it was one.
    Refused {
        account: i64,
        draft: Option<i64>,
        detail: String,
    },
}

pub type EventSink = Arc<dyn Fn(SyncEvent) + Send + Sync>;

/// Outcome of a round of the operation queue.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Drained {
    /// Operations handled.
    pub ran: u32,
    /// When the next one becomes due, if any (milliseconds).
    pub next: Option<i64>,
}
