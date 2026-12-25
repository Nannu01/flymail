//! Flymail core: domain types, settings and the traits that connect the other crates.
//!
//! `core` depends on no other Flymail crate. Concrete implementations (storage, providers,
//! keychain) live in their own crates and are wired together by the app.

pub mod agents;
pub mod mail;
pub mod pim;
pub mod secrets;
pub mod server;
pub mod settings;
pub mod vobject;

pub use secrets::{SecretError, SecretKey, SecretStore};
pub use settings::Settings;
