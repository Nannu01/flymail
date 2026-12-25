//! Contacts (Google People API, `CardDAV`, vCard) and sender pictures
//! (`docs/ARCHITECTURE.md` §4.6, §4.8).

pub mod avatar;
pub mod edit;
pub mod people;
pub mod sync;
pub mod vcard;

pub use sync::ContactSync;
