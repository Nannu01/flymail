use thiserror::Error;

#[derive(Debug, Error)]
pub enum StoreError {
    #[error("the database key is wrong or the file is not a Flymail database")]
    WrongKey,
    #[error("the database exists but its key is missing from the keychain")]
    KeyMissing,
    #[error("the database was created by a newer Flymail (schema {found}, supported {supported})")]
    TooNew { found: i64, supported: i64 },
    #[error("SQLCipher is not available in this build")]
    NoCipher,
    #[error("keychain: {0}")]
    Secret(#[from] flymail_core::SecretError),
    #[error("random number generator: {0}")]
    Random(String),
    #[error("sqlite: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("json: {0}")]
    Json(#[from] serde_json::Error),
    #[error("the database worker stopped")]
    WorkerGone,
}
