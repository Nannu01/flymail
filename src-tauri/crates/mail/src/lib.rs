//! Mail: the Gmail provider (its API), the IMAP and SMTP one, headers, HTML sanitization and the
//! Smart Inbox classifier.

pub mod classify;
pub mod compose;
pub mod devices;
pub mod discover;
pub mod gmail;
pub mod headers;
pub mod imap;
mod outbox;
mod provider;
pub mod sanitize;
mod sasl;
pub mod smtp;
pub mod sync;
pub mod unsubscribe;

pub use provider::Provider;
