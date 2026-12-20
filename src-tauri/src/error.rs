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

pub type CommandResult<T> = Result<T, CommandError>;
