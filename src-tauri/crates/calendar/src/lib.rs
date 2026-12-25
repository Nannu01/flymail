//! Calendars (`docs/ARCHITECTURE.md` §4.6): Google Calendar API and CalDAV, iCalendar files,
//! repeating events, invitations.

pub mod edit;
pub mod google;
pub mod ics;
pub mod recur;
pub mod sync;
pub mod time;

pub use edit::EditError;
pub use sync::{CalendarSync, PimError, Round};
