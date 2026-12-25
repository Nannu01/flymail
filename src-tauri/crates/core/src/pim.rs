//! Calendar and contact types shared by the store, the providers and the app commands.

use serde::{Deserialize, Serialize};
use specta::Type;
use specta_typescript::Number;

use crate::mail::Address;

/// The answer of a guest to an invitation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type, Default)]
#[serde(rename_all = "camelCase")]
pub enum Answer {
    #[default]
    NeedsAction,
    Accepted,
    Tentative,
    Declined,
}

impl Answer {
    /// The iCalendar `PARTSTAT`.
    #[must_use]
    pub fn as_partstat(self) -> &'static str {
        match self {
            Self::NeedsAction => "NEEDS-ACTION",
            Self::Accepted => "ACCEPTED",
            Self::Tentative => "TENTATIVE",
            Self::Declined => "DECLINED",
        }
    }

    #[must_use]
    pub fn from_partstat(s: &str) -> Self {
        match s.to_ascii_uppercase().as_str() {
            "ACCEPTED" => Self::Accepted,
            "TENTATIVE" => Self::Tentative,
            "DECLINED" => Self::Declined,
            _ => Self::NeedsAction,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Attendee {
    pub name: Option<String>,
    pub email: String,
    #[serde(default)]
    pub answer: Answer,
    #[serde(default)]
    pub optional: bool,
}

/// When an event takes place. The parts change together.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct When {
    /// Milliseconds since the epoch. All-day events go from midnight to midnight **UTC**, the
    /// end excluded: they are dates, not moments.
    #[specta(type = Number)]
    pub start: i64,
    #[specta(type = Number)]
    pub end: i64,
    pub all_day: bool,
    /// IANA name of the time zone the event was made in; `None` for UTC and all-day events.
    pub time_zone: Option<String>,
}

/// The video call of an event.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Call {
    /// A Google Meet still to be made: Google gives the link when the event is saved there.
    Meet,
    Link {
        url: String,
    },
}

impl Call {
    #[must_use]
    pub fn url(&self) -> Option<&str> {
        match self {
            Self::Meet => None,
            Self::Link { url } => Some(url),
        }
    }
}

impl From<String> for Call {
    fn from(url: String) -> Self {
        Self::Link { url }
    }
}

/// What the user can change in an event.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct EventFields {
    pub summary: String,
    pub description: String,
    pub location: String,
    pub when: When,
    /// iCalendar lines (`RRULE:…`, `EXDATE…:…`, `RDATE…:…`); empty if it does not repeat.
    pub recurrence: Vec<String>,
    pub attendees: Vec<Attendee>,
    /// Minutes before the start; `None` uses the calendar's default.
    pub reminders: Option<Vec<u32>>,
    /// The time counts as busy for others.
    pub busy: bool,
    pub call: Option<Call>,
}

impl EventFields {
    #[must_use]
    pub fn call_url(&self) -> Option<&str> {
        self.call.as_ref().and_then(Call::url)
    }
}

/// The fields of an event that changed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct EventPatch {
    pub summary: Option<String>,
    pub description: Option<String>,
    pub location: Option<String>,
    pub when: Option<When>,
    pub recurrence: Option<Vec<String>>,
    pub attendees: Option<Vec<Attendee>>,
    #[serde(with = "twice", skip_serializing_if = "Option::is_none")]
    pub reminders: Option<Option<Vec<u32>>>,
    pub busy: Option<bool>,
    #[serde(with = "twice", skip_serializing_if = "Option::is_none")]
    pub call: Option<Option<Call>>,
}

/// `Option<Option<T>>` in JSON: absent, `null` or a value.
mod twice {
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    #[allow(
        clippy::ref_option,
        clippy::option_option,
        reason = "the signatures serde wants"
    )]
    pub fn serialize<T: Serialize, S: Serializer>(
        v: &Option<Option<T>>,
        s: S,
    ) -> Result<S::Ok, S::Error> {
        v.as_ref().and_then(Option::as_ref).serialize(s)
    }

    #[allow(clippy::option_option, reason = "absent and null differ")]
    pub fn deserialize<'de, T: Deserialize<'de>, D: Deserializer<'de>>(
        d: D,
    ) -> Result<Option<Option<T>>, D::Error> {
        Option::deserialize(d).map(Some)
    }
}

impl EventPatch {
    /// What to change in `old` to get `new`.
    #[must_use]
    pub fn between(old: &EventFields, new: &EventFields) -> Self {
        fn changed<T: PartialEq + Clone>(old: &T, new: &T) -> Option<T> {
            (old != new).then(|| new.clone())
        }
        Self {
            summary: changed(&old.summary, &new.summary),
            description: changed(&old.description, &new.description),
            location: changed(&old.location, &new.location),
            when: changed(&old.when, &new.when),
            recurrence: changed(&old.recurrence, &new.recurrence),
            attendees: changed(&old.attendees, &new.attendees),
            reminders: changed(&old.reminders, &new.reminders),
            busy: changed(&old.busy, &new.busy),
            call: changed(&old.call, &new.call),
        }
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    pub fn apply(&self, to: &mut EventFields) {
        fn put<T: Clone>(new: Option<&T>, to: &mut T) {
            if let Some(v) = new {
                to.clone_from(v);
            }
        }
        put(self.summary.as_ref(), &mut to.summary);
        put(self.description.as_ref(), &mut to.description);
        put(self.location.as_ref(), &mut to.location);
        put(self.when.as_ref(), &mut to.when);
        put(self.recurrence.as_ref(), &mut to.recurrence);
        put(self.attendees.as_ref(), &mut to.attendees);
        put(self.reminders.as_ref(), &mut to.reminders);
        put(self.busy.as_ref(), &mut to.busy);
        put(self.call.as_ref(), &mut to.call);
    }
}

/// What a change to a repeating event is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum Scope {
    One,
    Following,
    All,
}

/// A phone number, a postal address… with what it is for (`home`, `work`, `mobile`, or the
/// user's own word).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Labeled {
    #[serde(default)]
    pub label: String,
    pub value: String,
}

/// What the user can change in a contact.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct ContactFields {
    pub given_name: String,
    pub family_name: String,
    pub nickname: String,
    pub organization: String,
    pub job_title: String,
    pub emails: Vec<Labeled>,
    pub phones: Vec<Labeled>,
    pub addresses: Vec<Labeled>,
    /// `YYYY-MM-DD`, or `--MM-DD` without the year.
    pub birthday: String,
    pub notes: String,
}

impl ContactFields {
    /// The name to show: the person's, or the company's, or the first address.
    #[must_use]
    pub fn display_name(&self) -> String {
        let full = format!("{} {}", self.given_name.trim(), self.family_name.trim());
        [
            full.trim(),
            self.nickname.trim(),
            self.organization.trim(),
            self.emails.first().map_or("", |e| e.value.trim()),
            self.phones.first().map_or("", |e| e.value.trim()),
        ]
        .into_iter()
        .find(|s| !s.is_empty())
        .unwrap_or("Senza nome")
        .to_owned()
    }
}

/// An event as read from an invitation or a provider, before it is stored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EventRecord {
    pub remote_id: String,
    pub uid: String,
    pub etag: Option<String>,
    /// A changed or cancelled occurrence: the series it belongs to, and when it was planned.
    pub series: Option<String>,
    pub recurrence_id: Option<i64>,
    pub fields: EventFields,
    pub status: EventStatus,
    pub organizer: Option<Address>,
    /// The user's own answer, if they are among the guests.
    pub my_answer: Option<Answer>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type, Default)]
#[serde(rename_all = "camelCase")]
pub enum EventStatus {
    #[default]
    Confirmed,
    Tentative,
    Cancelled,
}

impl EventStatus {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Confirmed => "confirmed",
            Self::Tentative => "tentative",
            Self::Cancelled => "cancelled",
        }
    }

    #[must_use]
    pub fn parse(s: &str) -> Self {
        match s.to_ascii_lowercase().as_str() {
            "tentative" => Self::Tentative,
            "cancelled" => Self::Cancelled,
            _ => Self::Confirmed,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fields() -> EventFields {
        EventFields {
            summary: "Lezione".into(),
            description: String::new(),
            location: "Aula 1".into(),
            when: When {
                start: 1000,
                end: 2000,
                all_day: false,
                time_zone: Some("Europe/Rome".into()),
            },
            recurrence: vec![],
            attendees: vec![],
            reminders: Some(vec![10]),
            busy: true,
            call: None,
        }
    }

    #[test]
    fn patches_carry_only_what_changed() {
        let old = fields();
        assert!(EventPatch::between(&old, &old).is_empty());
        let mut new = fields();
        new.summary = "Esame".into();
        new.reminders = None;
        new.call = Some(Call::Meet);
        let patch = EventPatch::between(&old, &new);
        let json = serde_json::to_string(&patch).unwrap();
        let patch: EventPatch = serde_json::from_str(&json).unwrap();
        assert_eq!(patch.reminders, Some(None), "back to the default");
        assert_eq!(patch.call, Some(Some(Call::Meet)));
        assert!(patch.when.is_none());
        // Someone else moved it meanwhile: both changes stay.
        let mut theirs = fields();
        theirs.location = "Aula 2".into();
        patch.apply(&mut theirs);
        assert_eq!(theirs.summary, "Esame");
        assert_eq!(theirs.location, "Aula 2");
        assert_eq!(theirs.reminders, None);

        let empty = serde_json::to_string(&EventPatch::default()).unwrap();
        assert!(
            serde_json::from_str::<EventPatch>(&empty)
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn contacts_always_have_a_name() {
        let mut c = ContactFields::default();
        assert_eq!(c.display_name(), "Senza nome");
        c.emails.push(Labeled {
            label: "home".into(),
            value: "a@b.it".into(),
        });
        assert_eq!(c.display_name(), "a@b.it");
        c.family_name = "Rossi".into();
        assert_eq!(c.display_name(), "Rossi");
    }
}
