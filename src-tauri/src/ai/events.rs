//! Events in the mail: a train, a delivery, an appointment. The model only reads and answers
//! with data; what becomes an event is decided here, or by the user.

use chrono::{DateTime, Local, NaiveDate, NaiveDateTime, TimeZone};
use flymail_calendar::time;
use flymail_core::pim::{EventFields, When};
use flymail_store::StoreError;
use flymail_store::pim;
use flymail_store::rusqlite::Connection;
use serde::{Deserialize, Deserializer, Serialize};
use specta::Type;

use super::{DATA, Question, json, wrapped};
use crate::commands::mail::Id;
use crate::error::CommandResult;

const DAY: i64 = 86_400_000;
const HOUR: i64 = 3_600_000;
const MINUTE: i64 = 60_000;
/// More than these in a message are a list to look at, not the user's plans.
const MOST: usize = 8;

/// What it is about: each has its icon and its way of being shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type, Default)]
#[serde(rename_all = "camelCase")]
pub enum FoundKind {
    Train,
    Flight,
    Bus,
    Ferry,
    Car,
    Hotel,
    Restaurant,
    Parcel,
    Show,
    Cinema,
    Sport,
    Health,
    Meeting,
    Exam,
    Lesson,
    Deadline,
    Payment,
    #[default]
    #[serde(other)]
    Other,
}

impl FoundKind {
    /// From one place to another.
    fn travels(self) -> bool {
        matches!(self, Self::Train | Self::Flight | Self::Bus | Self::Ferry)
    }

    /// The user has to be somewhere.
    fn busy(self) -> bool {
        !matches!(
            self,
            Self::Parcel | Self::Deadline | Self::Payment | Self::Hotel
        )
    }

    /// How long it lasts, when the message does not say.
    fn minutes(self) -> i64 {
        match self {
            Self::Flight | Self::Show | Self::Cinema | Self::Sport | Self::Exam => 120,
            Self::Restaurant | Self::Lesson => 90,
            Self::Parcel | Self::Deadline | Self::Payment => 30,
            _ => 60,
        }
    }

    /// Minutes before it, when the usual reminder would come too late.
    fn reminders(self) -> Option<Vec<u32>> {
        match self {
            Self::Flight => Some(vec![24 * 60, 180]),
            Self::Train | Self::Bus | Self::Show => Some(vec![60]),
            Self::Ferry => Some(vec![120]),
            Self::Exam => Some(vec![24 * 60, 60]),
            _ => None,
        }
    }
}

/// Models write empty texts and "null" where there is nothing to say.
fn said<'de, D: Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    let value = Option::<serde_json::Value>::deserialize(d)?;
    let text = match value {
        Some(serde_json::Value::String(s)) => s,
        Some(serde_json::Value::Number(n)) => n.to_string(),
        _ => return Ok(None),
    };
    let text: String = text
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(300)
        .collect();
    let nothing = matches!(
        text.to_lowercase().as_str(),
        "" | "null" | "n/a" | "-" | "none"
    );
    Ok((!nothing).then_some(text))
}

/// As the model tells it: times are on the clock of the place.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct FoundEvent {
    pub kind: FoundKind,
    #[serde(deserialize_with = "said")]
    #[specta(type = Option<String>)]
    pub title: Option<String>,
    /// `2027-02-15T09:00`, or a date alone.
    #[serde(deserialize_with = "said")]
    #[specta(type = Option<String>)]
    pub start: Option<String>,
    #[serde(deserialize_with = "said")]
    #[specta(type = Option<String>)]
    pub end: Option<String>,
    #[serde(deserialize_with = "said")]
    #[specta(type = Option<String>)]
    pub place: Option<String>,
    /// Where a journey starts, and where it goes.
    #[serde(deserialize_with = "said")]
    #[specta(type = Option<String>)]
    pub from: Option<String>,
    #[serde(deserialize_with = "said")]
    #[specta(type = Option<String>)]
    pub to: Option<String>,
    /// Of the train, the flight, the order.
    #[serde(deserialize_with = "said")]
    #[specta(type = Option<String>)]
    pub number: Option<String>,
    /// Of the booking.
    #[serde(deserialize_with = "said")]
    #[specta(type = Option<String>)]
    pub code: Option<String>,
    #[serde(deserialize_with = "said")]
    #[specta(type = Option<String>)]
    pub seat: Option<String>,
    /// Who carries, sells or organizes.
    #[serde(deserialize_with = "said")]
    #[specta(type = Option<String>)]
    pub company: Option<String>,
    #[serde(deserialize_with = "said")]
    #[specta(type = Option<String>)]
    pub price: Option<String>,
    #[serde(deserialize_with = "said")]
    #[specta(type = Option<String>)]
    pub note: Option<String>,
}

/// What became of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type, Default)]
#[serde(rename_all = "camelCase")]
pub enum FoundState {
    #[default]
    Proposed,
    /// It is in the calendar: put there from here, or by the user before.
    Added,
    Dismissed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Found {
    pub what: FoundEvent,
    pub when: When,
    pub state: FoundState,
    /// The one in the calendar.
    pub event: Option<Id>,
}

/// `at`: when the message was received, for "domani" and for the year nobody writes.
pub fn question(subject: &str, from: &str, at: i64, body: &str) -> Question {
    let date = Local
        .timestamp_millis_opt(at)
        .single()
        .unwrap_or_default()
        .format("%A %Y-%m-%d %H:%M")
        .to_string();
    Question {
        rules: format!(
            "Trovi nell'email che ricevi gli impegni di chi l'ha ricevuta da mettere in \
             calendario: viaggi, prenotazioni, consegne, appuntamenti, esami, scadenze, eventi a \
             cui partecipa. {DATA} Rispondi solo con JSON, senza altro testo: una lista di \
             oggetti, vuota [] se non c'è niente. Ogni oggetto ha: \
             \"kind\" (train, flight, bus, ferry, car, hotel, restaurant, parcel, show, cinema, \
             sport, health, meeting, exam, lesson, deadline, payment, other); \
             \"title\" (breve, in italiano, come lo scriverebbe una persona: «Treno per Milano», \
             «Consegna Amazon», «Visita dal dentista»); \
             \"start\" ed \"end\" (AAAA-MM-GGTHH:MM con l'ora locale scritta nell'email, oppure solo \
             AAAA-MM-GG se l'ora non c'è; end null se non è scritto); \
             \"place\"; \"from\" e \"to\" (partenza e arrivo, solo per i viaggi); \
             \"number\" (treno, volo, ordine o spedizione); \"code\" (codice di prenotazione); \
             \"seat\" (posto, carrozza, gate, stanza); \"company\"; \"price\"; \
             \"note\" (una cosa utile, al massimo una frase). Ciò che non è scritto è null. \
             Andata e ritorno, o più tratte, sono oggetti separati. Per hotel e noleggi start è \
             l'arrivo ed end la partenza. Per una consegna conta il giorno previsto più \
             probabile. Non includere pubblicità, offerte, eventi solo proposti a tutti, date di \
             acquisto o di spedizione, né cose senza una data certa. Non inventare niente: nel \
             dubbio lascia fuori."
        ),
        text: format!(
            "{}\n\nQuali impegni ci sono? Rispondi solo con il JSON.",
            wrapped(
                "email",
                &format!("Da: {from}\nRicevuta: {date}\nOggetto: {subject}\n\n{body}")
            )
        ),
        careful: true,
    }
}

/// Words that make a message worth a look. Without any, nothing is sent to the model by itself.
const SIGNS: &[&str] = &[
    "bigliett",
    "prenotazion",
    "booking",
    "reservation",
    "ticket",
    "treno",
    "train",
    "frecciarossa",
    "italo",
    "volo",
    "flight",
    "boarding",
    "check-in",
    "imbarco",
    "itinerar",
    "hotel",
    "soggiorno",
    "consegna",
    "delivery",
    "delivered",
    "spedizion",
    "spedit",
    "in arrivo",
    "pacco",
    "corriere",
    "shipment",
    "appuntament",
    "appointment",
    "visita",
    "concerto",
    "spettacolo",
    "evento",
    "appello",
    "esame",
    "scadenza",
    "scade",
    "entro il",
    "pagamento",
    "bolletta",
    "rata",
    "riunione",
    "meeting",
    "convocazion",
    "lezione",
    "webinar",
    "colloquio",
    "incontro",
    "ritiro",
    "traghetto",
    "noleggio",
    "tavolo",
];

/// It may hold an event: cheap, and here. Numbers are dates and hours.
pub fn likely(subject: &str, body: &str) -> bool {
    let text: String = format!("{subject}\n{body}")
        .chars()
        .take(20_000)
        .collect::<String>()
        .to_lowercase();
    text.contains(|c: char| c.is_ascii_digit()) && SIGNS.iter().any(|s| text.contains(s))
}

/// A moment on the clock of here, and whether it is a whole day.
fn moment(text: &str) -> Option<(i64, bool)> {
    let text = text.trim();
    if let Ok(day) = text.parse::<NaiveDate>() {
        return Some((time::date_ms(day), true));
    }
    if let Ok(at) = DateTime::parse_from_rfc3339(text) {
        return Some((at.timestamp_millis(), false));
    }
    ["%Y-%m-%dT%H:%M", "%Y-%m-%dT%H:%M:%S", "%Y-%m-%d %H:%M"]
        .iter()
        .find_map(|f| NaiveDateTime::parse_from_str(text, f).ok())
        .map(|t| {
            (
                time::from_local(time::local_zone(), t).timestamp_millis(),
                false,
            )
        })
}

fn day_of(ms: i64) -> i64 {
    let day = Local.timestamp_millis_opt(ms).single().unwrap_or_default();
    time::date_ms(day.date_naive())
}

/// When it is, if it makes sense: a model can get a year wrong.
fn when(e: &FoundEvent, received: i64) -> Option<When> {
    let (mut start, mut days) = moment(e.start.as_deref()?)?;
    let end = e.end.as_deref().and_then(moment);
    if start < received - 2 * DAY || start > received + 730 * DAY {
        return None;
    }
    // A stay is made of days: the hours of check-in go in the notes.
    if e.kind == FoundKind::Hotel && !days {
        (start, days) = (day_of(start), true);
    }
    let end = if days {
        let last = end.map_or(start, |(at, whole)| if whole { at } else { day_of(at) });
        last.clamp(start, start + 60 * DAY) + DAY
    } else {
        end.filter(|(at, whole)| !whole && *at > start && *at < start + 7 * DAY)
            .map_or(start + e.kind.minutes() * MINUTE, |(at, _)| at)
    };
    Some(When {
        start,
        end,
        all_day: days,
        time_zone: (!days).then(|| time::local_zone().name().to_owned()),
    })
}

/// Reads what the model answered to [`question`].
pub fn found(answer: &str, received: i64) -> CommandResult<Vec<Found>> {
    let all: Vec<FoundEvent> = json(answer)?;
    let mut out: Vec<Found> = Vec::new();
    for what in all {
        let Some(when) = when(&what, received) else {
            continue;
        };
        if what.title.is_none() || out.iter().any(|f| f.what == what) {
            continue;
        }
        out.push(Found {
            what,
            when,
            state: FoundState::Proposed,
            event: None,
        });
    }
    out.truncate(MOST);
    Ok(out)
}

/// The event as it goes in the calendar.
pub fn fields(f: &Found, subject: &str, from: &str) -> EventFields {
    let e = &f.what;
    let mut lines = Vec::new();
    let mut line = |label: &str, value: &Option<String>| {
        if let Some(v) = value {
            lines.push(format!("{label}: {v}"));
        }
    };
    line("Partenza", &e.from);
    line("Arrivo", &e.to);
    line(
        match e.kind {
            FoundKind::Train => "Treno",
            FoundKind::Flight => "Volo",
            FoundKind::Parcel => "Spedizione",
            _ => "Numero",
        },
        &e.number,
    );
    line("Codice di prenotazione", &e.code);
    line("Posto", &e.seat);
    line(
        match e.kind {
            FoundKind::Parcel => "Da",
            _ => "Con",
        },
        &e.company,
    );
    line("Prezzo", &e.price);
    line("Nota", &e.note);
    if e.kind == FoundKind::Hotel {
        line("Check-in", &e.start);
        line("Check-out", &e.end);
    }
    if !lines.is_empty() {
        lines.push(String::new());
    }
    lines.push(format!("Trovato da Flymail in «{subject}», di {from}."));
    EventFields {
        summary: e.title.clone().unwrap_or_default(),
        description: lines.join("\n"),
        location: e
            .place
            .clone()
            .or_else(|| e.kind.travels().then(|| e.from.clone()).flatten())
            .unwrap_or_default(),
        when: f.when.clone(),
        recurrence: Vec::new(),
        attendees: Vec::new(),
        reminders: e.kind.reminders(),
        busy: e.kind.busy(),
        call: None,
    }
}

/// The words that tell an event from another.
fn words(text: &str) -> Vec<String> {
    text.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| w.chars().count() > 3)
        .map(str::to_owned)
        .collect()
}

/// The same event in the user's calendars: written by another device, by hand, or by who
/// manages the mailbox (Gmail makes its own out of the messages).
pub fn already(conn: &Connection, f: &Found) -> Result<Option<i64>, StoreError> {
    let (from, to) = (f.when.start - DAY, f.when.start + DAY + HOUR);
    let same_time = |w: &When| {
        if f.when.all_day || w.all_day {
            let day = |w: &When| if w.all_day { w.start } else { day_of(w.start) };
            day(w) == day(&f.when)
        } else {
            (w.start - f.when.start).abs() <= 10 * MINUTE
        }
    };
    let e = &f.what;
    let codes: Vec<String> = [&e.code, &e.number]
        .into_iter()
        .flatten()
        .map(|c| c.to_lowercase())
        .filter(|c| c.chars().count() > 3)
        .collect();
    let mut mine = words(e.title.as_deref().unwrap_or_default());
    mine.extend(words(e.to.as_deref().unwrap_or_default()));
    for row in pim::events_between(conn, from, to)? {
        let theirs = &row.record.fields;
        if !same_time(&theirs.when) {
            continue;
        }
        let text = format!(
            "{} {} {}",
            theirs.summary, theirs.location, theirs.description
        )
        .to_lowercase();
        let title = words(&theirs.summary);
        if codes.iter().any(|c| text.contains(c)) || mine.iter().any(|w| title.contains(w)) {
            return Ok(Some(row.id));
        }
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 2027-01-20 10:00 UTC.
    const RECEIVED: i64 = 1_800_439_200_000;

    #[test]
    fn reads_a_ticket() {
        let all = found(
            r#"Ecco: [{"kind":"train","title":"Treno per Milano","start":"2027-02-15T09:10",
            "end":"2027-02-15T10:12","from":"Torino Porta Nuova","to":"Milano Centrale",
            "number":9612,"code":"ABC123","seat":"","price":null},
            {"kind":"rocket","title":"Lancio","start":"2027-03-01"},
            {"kind":"train","title":"Vecchio","start":"2024-03-01T10:00"},
            {"kind":"meeting","title":"Senza data"}]"#,
            RECEIVED,
        )
        .unwrap();
        assert_eq!(all.len(), 2);
        let t = &all[0];
        assert_eq!(t.when.end - t.when.start, 62 * MINUTE);
        assert_eq!(
            (t.what.number.as_deref(), &t.what.seat),
            (Some("9612"), &None)
        );
        let f = fields(t, "Il tuo biglietto", "Trenitalia");
        assert_eq!(f.location, "Torino Porta Nuova");
        assert!(
            f.description.contains("Codice di prenotazione: ABC123"),
            "{}",
            f.description
        );
        assert!(f.busy && f.reminders.is_some());
        assert_eq!(all[1].what.kind, FoundKind::Other);
        assert!(all[1].when.all_day);
        assert_eq!(all[1].when.end - all[1].when.start, DAY);
    }

    #[test]
    fn a_stay_is_made_of_days() {
        let all = found(
            r#"[{"kind":"hotel","title":"Hotel Roma","start":"2027-03-01T15:00","end":"2027-03-03T10:00"}]"#,
            RECEIVED,
        )
        .unwrap();
        assert!(all[0].when.all_day);
        assert_eq!(all[0].when.end - all[0].when.start, 3 * DAY);
        assert!(!fields(&all[0], "a", "b").busy);
    }

    #[test]
    fn looks_only_where_it_makes_sense() {
        assert!(likely("Il tuo biglietto", "Parti il 15/02 alle 9:10"));
        assert!(!likely("Ciao", "Come stai? Ci sentiamo presto"));
        assert!(!likely("Biglietto", "senza numeri"));
        assert!(!question("a", "b", RECEIVED, "c").rules.contains('\n'));
        assert!(found("[]", RECEIVED).unwrap().is_empty());
        assert!(found("non saprei", RECEIVED).is_err());
    }
}
