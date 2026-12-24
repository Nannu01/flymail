//! Errors returned to the frontend: a stable machine-readable kind plus a readable message.
//! Never include secrets or message content here.

use serde::Serialize;
use specta::Type;

#[derive(Debug, Clone, Copy, Serialize, Type, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum ErrorKind {
    /// The local database could not be opened (see `DatabaseInfo` for details).
    DatabaseUnavailable,
    Database,
    /// The system keychain refused or failed.
    Keychain,
    UpdateNoToken,
    UpdateBadToken,
    UpdateNoAccess,
    UpdateNoRelease,
    UpdateForbidden,
    UpdateNetwork,
    /// The package or its signature did not verify: nothing was installed.
    UpdateSignature,
    UpdateInvalid,
    /// Something the request names does not exist (any more).
    NotFound,
    /// The request is malformed (e.g. an empty account name).
    Invalid,
    /// More attachments than a message can carry.
    TooLarge,
    /// The network or the provider failed; retrying later may work.
    Network,
    /// The account cannot be reached until it is reconnected.
    AccountUnavailable,
    /// No Google OAuth client is saved yet (`docs/SETUP_GOOGLE.md`).
    GoogleNoClient,
    /// Google rejected the client ID or secret.
    GoogleBadClient,
    /// The user refused consent in the browser.
    GoogleDenied,
    /// The consent was not completed in time.
    GoogleTimeout,
    GoogleCancelled,
    /// Consent given without the Gmail permission.
    GoogleMissingScopes,
    /// Reconnect: the user signed in with a different Google account.
    GoogleWrongAccount,
    /// Google revoked the access (password change, removed from the account…).
    GoogleRevoked,
    GoogleProtocol,
}

#[derive(Debug, Clone, Serialize, Type, thiserror::Error)]
#[serde(rename_all = "camelCase")]
#[error("{message}")]
pub struct CommandError {
    pub kind: ErrorKind,
    pub message: String,
}

impl CommandError {
    pub fn new(kind: ErrorKind, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
        }
    }
}

impl From<flymail_store::StoreError> for CommandError {
    fn from(e: flymail_store::StoreError) -> Self {
        tracing::error!(error = %e, "database error");
        Self::new(ErrorKind::Database, e.to_string())
    }
}

impl From<flymail_core::SecretError> for CommandError {
    fn from(e: flymail_core::SecretError) -> Self {
        tracing::error!(error = %e, "keychain error");
        Self::new(ErrorKind::Keychain, e.to_string())
    }
}

impl From<flymail_auth::google::AuthError> for CommandError {
    fn from(e: flymail_auth::google::AuthError) -> Self {
        use flymail_auth::google::AuthError as A;
        let kind = match &e {
            A::Denied(_) => ErrorKind::GoogleDenied,
            A::Timeout => ErrorKind::GoogleTimeout,
            A::InvalidGrant => ErrorKind::GoogleRevoked,
            A::InvalidClient => ErrorKind::GoogleBadClient,
            A::MissingScopes(_) => ErrorKind::GoogleMissingScopes,
            A::Network(_) => ErrorKind::Network,
            A::StateMismatch | A::Protocol(_) => ErrorKind::GoogleProtocol,
        };
        tracing::warn!(error = %e, "Google authorization failed");
        Self::new(kind, e.to_string())
    }
}

impl From<flymail_mail::gmail::SyncError> for CommandError {
    fn from(e: flymail_mail::gmail::SyncError) -> Self {
        use flymail_mail::gmail::{GmailError, SyncError};
        match e {
            SyncError::Store(e) => e.into(),
            SyncError::Gmail(GmailError::Auth(a)) => a.into(),
            SyncError::Gmail(GmailError::NotFound) => {
                Self::new(ErrorKind::NotFound, "not found on the server")
            }
            other => {
                tracing::warn!(error = %other, "mail request failed");
                Self::new(ErrorKind::Network, other.to_string())
            }
        }
    }
}

pub type CommandResult<T> = Result<T, CommandError>;
