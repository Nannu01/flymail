//! Authentication: OS keychain access now; OAuth2 with PKCE on loopback in phase 2.

pub mod keychain;

pub use keychain::{KeychainStore, SERVICE};
