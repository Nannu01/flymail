//! Gmail through its REST API (D2): threads, labels and `historyId` come from Google.

pub mod api;
mod bulk;
pub mod convert;
mod outbox;
pub mod quota;
pub mod sync;

pub use api::{GmailClient, GmailError};
pub use outbox::Drained;
pub use sync::{EventSink, GmailSync, Stage, SyncError, SyncEvent};
