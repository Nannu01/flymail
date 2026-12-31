//! Local database: SQLite encrypted with SQLCipher, versioned migrations, FTS5.
//!
//! Concurrency model (see `docs/ARCHITECTURE.md` §4.1): WAL mode, **one writer thread** that
//! runs jobs in transactions, and a small **pool of read-only connections**. Async callers use
//! [`Store::read`] and [`Store::write`]; the SQL itself always runs on blocking threads.

pub mod agents;
pub mod backup;
pub mod compose;
pub mod contacts;
pub mod devices;
mod error;
pub mod found;
pub mod imap;
mod key;
pub mod lessons;
pub mod mail;
mod migrations;
pub mod notify;
pub mod ops;
pub mod pim;
mod pool;
pub mod portable;
pub mod search;
pub mod servers;
pub mod settings;
pub mod snooze;
#[cfg(feature = "synthetic")]
pub mod synthetic;

pub use error::StoreError;
pub use key::{DbKey, KeyStatus, provision_key};
pub use migrations::{LATEST_VERSION, MIGRATIONS};
pub use pool::{OpenInfo, Store};
pub use rusqlite;
