//! Gmail through its REST API (D2): threads, labels and `historyId` come from Google.

pub mod api;
pub mod convert;
pub mod sync;

pub use api::{GmailClient, GmailError};
pub use sync::{EventSink, GmailSync, SyncError, SyncEvent};
