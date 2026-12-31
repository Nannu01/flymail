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

use super::{DATA, Job, Question, json, wrapped};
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
    /// Food on its way: Glovo, Deliveroo.
    Delivery,
    Show,
    Cinema,
    Sport,
    Health,
    Meeting,
    Exam,
    Lesson,
    /// Something ends, or must be there, by a day.
    Deadline,
    /// Money to be paid, by a day or without.
    Bill,
    /// Money already paid, or received.
    Payment,
    /// Something the user has to do, check or hand in, with a day or without.
    Task,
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
            Self::Parcel | Self::Deadline | Self::Bill | Self::Payment | Self::Hotel | Self::Task
        )
    }

    /// Worth showing also when nobody knows the day.
    fn timeless(self) -> bool {
        matches!(
            self,
            Self::Task | Self::Bill | Self::Payment | Self::Parcel | Self::Delivery
        )
    }

    /// The hour is the last one, not when it starts.
    fn due(self) -> bool {
        matches!(self, Self::Deadline | Self::Bill | Self::Task)
    }

    /// As the card of the app calls it.
    fn name(self) -> &'static str {
        match self {
            Self::Train => "treno",
            Self::Flight => "volo",
            Self::Bus => "autobus",
            Self::Ferry => "traghetto",
            Self::Car => "auto",
            Self::Hotel => "soggiorno",
            Self::Restaurant => "ristorante",
            Self::Parcel => "consegna",
            Self::Delivery => "delivery",
            Self::Show => "spettacolo",
            Self::Cinema => "cinema",
            Self::Sport => "sport",
            Self::Health => "visita",
            Self::Meeting => "incontro",
            Self::Exam => "esame",
            Self::Lesson => "lezione",
            Self::Deadline => "scadenza",
            Self::Bill => "da pagare",
            Self::Payment => "pagamento",
            Self::Task => "task",
            Self::Other => "evento",
        }
    }

    /// How long it lasts, when the message does not say.
    fn minutes(self) -> i64 {
        match self {
            Self::Flight | Self::Show | Self::Cinema | Self::Sport | Self::Exam => 120,
            Self::Restaurant | Self::Lesson => 90,
            Self::Parcel
            | Self::Delivery
            | Self::Deadline
            | Self::Bill
            | Self::Payment
            | Self::Task => 30,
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

/// `null` where it should say no.
fn yes<'de, D: Deserializer<'de>>(d: D) -> Result<bool, D::Error> {
    Ok(serde_json::Value::deserialize(d)?
        .as_bool()
        .unwrap_or(false))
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
    /// How it was paid: `PayPal`, `Visa 1234`.
    #[serde(deserialize_with = "said")]
    #[specta(type = Option<String>)]
    pub method: Option<String>,
    #[serde(deserialize_with = "said")]
    #[specta(type = Option<String>)]
    pub note: Option<String>,
    /// Over already: paid, delivered, handed in.
    #[serde(deserialize_with = "yes")]
    #[specta(type = bool)]
    pub done: bool,
}

impl FoundEvent {
    /// A bill that was paid is a payment, and a payment is over.
    fn settle(&mut self) {
        if self.kind == FoundKind::Bill && self.done {
            self.kind = FoundKind::Payment;
        }
        self.done |= self.kind == FoundKind::Payment;
    }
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
    /// The user did what there was to do.
    Done,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Found {
    pub what: FoundEvent,
    /// `None`: nobody said when.
    #[serde(default)]
    pub when: Option<When>,
    pub state: FoundState,
    /// The one in the calendar.
    pub event: Option<Id>,
    /// What the model had taken it for, before the user said what it is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub was: Option<FoundKind>,
}

impl Found {
    /// Puts it away, says it is done, or takes it back. A bill becomes a payment, and back.
    pub fn mark(&mut self, state: FoundState) {
        let e = &mut self.what;
        match (state, self.state, e.kind) {
            (FoundState::Done, _, FoundKind::Bill) => (e.kind, e.done) = (FoundKind::Payment, true),
            (FoundState::Proposed, FoundState::Done, FoundKind::Payment) => {
                (e.kind, e.done) = (FoundKind::Bill, false);
            }
            _ => {}
        }
        self.state = state;
    }

    /// The user says what it is.
    pub fn change(&mut self, kind: FoundKind, received: i64) {
        let old = self.what.kind;
        if old == kind {
            return;
        }
        let first = *self.was.get_or_insert(old);
        if first == kind {
            self.was = None;
        }
        // "Consegna Enel" is not the title of a payment.
        if let Some(title) = &self.what.title {
            let (word, rest) = title.split_once(' ').unwrap_or((title.as_str(), ""));
            let same = word.to_lowercase() == noun(old)
                || (old == FoundKind::Parcel && word.eq_ignore_ascii_case("ordine"));
            if same {
                let name = noun(kind);
                let (first, end) = name.split_at(1);
                let title = format!("{}{end} {rest}", first.to_uppercase());
                self.what.title = Some(title.trim().to_owned());
            }
        }
        self.what.kind = kind;
        self.what.done = kind == FoundKind::Payment;
        if self.state == FoundState::Done {
            self.state = FoundState::Proposed;
        }
        if let Some(when) = when(&self.what, received) {
            self.when = Some(when);
        }
    }
}

/// The word a title begins with.
fn noun(kind: FoundKind) -> &'static str {
    match kind {
        FoundKind::Bill => FoundKind::Payment.name(),
        k => k.name(),
    }
}

/// What the user corrected before, for the messages like those.
pub fn lessons(all: &[(String, String, Vec<Found>)]) -> String {
    all.iter()
        .flat_map(|(from, subject, found)| {
            found.iter().filter_map(move |f| {
                let was = f.was?;
                let short = |t: &str| t.chars().take(80).collect::<String>();
                Some(format!(
                    "- «{}» di {}: è {}, non {}",
                    short(subject),
                    short(from),
                    key(f.what.kind),
                    key(was)
                ))
            })
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// The name of a kind in the answers of the model.
fn key(kind: FoundKind) -> String {
    serde_json::to_value(kind)
        .ok()
        .and_then(|v| v.as_str().map(str::to_owned))
        .unwrap_or_default()
}

/// `at`: when the message was received, for "domani" and for the year nobody writes. `lessons`:
/// what the user corrected ([`lessons`]).
pub fn question(subject: &str, from: &str, at: i64, body: &str, lessons: &str) -> Question {
    Question {
        rules: rules(
            "nell'email che ricevi",
            "una lista di oggetti, vuota [] se non c'è niente.",
        ),
        text: format!(
            "{}{}\n\nChe cosa c'è? Rispondi solo con il JSON.",
            wrapped("email", &letter(subject, from, at, body)),
            taught(lessons)
        ),
        job: Job::Read,
    }
}

/// A message among others.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Letter {
    pub subject: String,
    pub from: String,
    pub at: i64,
    pub body: String,
}

/// The same for several messages: a question alone costs less than one each.
pub fn many(all: &[Letter], lessons: &str) -> Question {
    let mut text = String::new();
    for (n, l) in all.iter().enumerate() {
        // One must not pass itself off as another.
        let one = letter(&l.subject, &l.from, l.at, &l.body)
            .replace("<email_", "< email_")
            .replace("</email_", "< /email_");
        text.push_str(&wrapped(&format!("email_{}", n + 1), &one));
        text.push_str("\n\n");
    }
    Question {
        rules: rules(
            "in ciascuna delle email che ricevi, numerate e indipendenti l'una dall'altra,",
            "una lista con un oggetto per ogni email, {\"email\": numero, \"found\": [oggetti \
             trovati]}, con found vuota [] se in quella email non c'è niente. Ciò che dice una \
             email non vale per le altre.",
        ),
        text: format!(
            "{}{}\n\nChe cosa c'è in ciascuna delle {} email? Rispondi solo con il JSON.",
            text.trim_end(),
            taught(lessons),
            all.len()
        ),
        job: Job::Read,
    }
}

/// Reads the answer to [`many`]: what there is in each, in order.
pub fn found_in(answer: &str, all: &[Letter]) -> CommandResult<Vec<Vec<Found>>> {
    #[derive(Deserialize)]
    struct One {
        email: usize,
        #[serde(default)]
        found: serde_json::Value,
    }
    let list: Vec<One> = json(answer)?;
    let mut out = vec![Vec::new(); all.len()];
    for one in list {
        let Some(n) = one.email.checked_sub(1).filter(|n| *n < all.len()) else {
            continue;
        };
        if one.found.is_array() {
            out[n] = found(&one.found.to_string(), all[n].at)?;
        }
    }
    Ok(out)
}

fn letter(subject: &str, from: &str, at: i64, body: &str) -> String {
    let date = Local
        .timestamp_millis_opt(at)
        .single()
        .unwrap_or_default()
        .format("%A %Y-%m-%d %H:%M")
        .to_string();
    format!("Da: {from}\nRicevuta: {date}\nOggetto: {subject}\n\n{body}")
}

fn taught(lessons: &str) -> String {
    if lessons.is_empty() {
        return String::new();
    }
    format!(
        "\n\nL'utente ha corretto il tipo di altre email: per quelle simili usa il \
         tipo giusto.\n{}",
        wrapped("correzioni", lessons)
    )
}

/// `what`: where to look. `shape`: how to answer.
fn rules(what: &str, shape: &str) -> String {
    format!(
        "Trovi {what} ciò che riguarda di persona chi l'ha ricevuta: viaggi, \
             prenotazioni, consegne, appuntamenti, esami, scadenze, somme da pagare, pagamenti fatti e cose da fare. \
             {DATA} Rispondi solo con JSON, senza altro testo: {shape} Ogni oggetto trovato ha: \
             \"kind\" (train, flight, bus, ferry, car, hotel, restaurant, parcel, delivery, show, cinema, \
             sport, health, meeting, exam, lesson, deadline, bill, payment, task, other); \
             \"title\" (breve, in italiano, come lo scriverebbe una persona: «Treno per Milano», \
             «Consegna Amazon», «Bolletta della luce», «Compilare il modulo di iscrizione»); \
             \"start\" ed \"end\" (AAAA-MM-GGTHH:MM con l'ora locale scritta nell'email, oppure solo \
             AAAA-MM-GG se l'ora non c'è; end null se non è scritto); \
             \"place\"; \"from\" e \"to\" (partenza e arrivo, solo per i viaggi); \
             \"number\" (treno, volo, ordine, spedizione, fattura, ricevuta, transazione); \"code\" (codice di prenotazione); \
             \"seat\" (posto, carrozza, gate, stanza); \"company\"; \"price\" (il totale con la valuta); \
             \"method\" (come è stato pagato: «PayPal», «Visa 1234»); \
             \"note\" (una cosa utile, al massimo una frase); \"done\" (true se è già concluso: \
             pagato, consegnato). Ciò che non è scritto è null. {KINDS} \
             Andata e ritorno, o più tratte, sono oggetti separati. Per hotel e noleggi start è \
             l'arrivo ed end la partenza. Una data è obbligatoria, tranne che per task, bill, payment, delivery e \
             parcel, dove start è null se non c'è. Non includere pubblicità, offerte, eventi solo \
             proposti a tutti. Non inventare niente: nel dubbio lascia fuori."
    )
}

/// Where a model goes wrong: what looks like an order and is a payment.
const KINDS: &str = "Per scegliere kind guarda che cosa vuole dire l'email, non quali parole usa. \
    payment: soldi già pagati, addebitati o rimborsati, cioè ricevute, conferme di pagamento, \
    rinnovi avvenuti di abbonamenti, messaggi di banche o PayPal, fatture già saldate; anche se cita \
    un ordine o un negozio. Start è il giorno del pagamento. \
    bill: soldi che chi ha ricevuto l'email deve ancora pagare, cioè bollette, fatture da saldare, \
    rate, tasse, solleciti, rinnovi in arrivo; start è il termine, se c'è. Un addebito automatico \
    futuro è bill, uno già avvenuto è payment. \
    Le ricevute di PayPal, Klarna, Satispay, banche, Apple e Google sono sempre payment anche se \
    elencano un prodotto o un ordine: company è chi ha ricevuto i soldi, non PayPal, e il titolo \
    dice che cosa è stato pagato. \
    parcel: scrive il negozio o il corriere, e c'è un oggetto che deve arrivare a casa o a un punto \
    di ritiro, cioè ordine di un prodotto fisico, spedizione, consegna, ritiro; start è il giorno di \
    consegna previsto, mai quello dell'acquisto. Se la stessa email del negozio conferma un prodotto \
    da spedire e il suo prezzo, fai un solo parcel con price. Biglietti, servizi digitali, app e \
    abbonamenti non sono mai parcel. \
    delivery: cibo o spesa portati a casa da Glovo, Deliveroo, Just Eat, Uber Eats e simili, anche \
    se l'email è la ricevuta; company è il servizio, il titolo dice il ristorante, start è l'ora di \
    arrivo se c'è. \
    task: chi ha ricevuto l'email deve fare, controllare, compilare, firmare, consegnare o \
    rispondere a qualcosa, cioè un modulo, un assignment, un documento da mandare; il titolo comincia \
    con un verbo all'infinito e start è il termine, se c'è. Non sono task i consigli, i pulsanti \
    facoltativi, «scopri», «leggi», «valutaci», né i codici di accesso. \
    deadline: finisce o scade qualcosa in un giorno e non c'è un'azione precisa da fare né una somma \
    da pagare. exam: appelli e prove. Ogni cosa compare una volta sola, con il tipo più preciso.";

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
    "il tuo ordine",
    "your order",
    "order confirm",
    "abbonament",
    "subscription",
    "rinnov",
    "renewal",
    "iscrizion",
    "tracking",
    "check in",
    "deposito",
    "tirocinio",
    "saldo",
];

/// Words of something to do, or of money: they count also in a message without numbers.
const TO_DO: &[&str] = &[
    "compila",
    "modulo",
    "questionario",
    "assignment",
    "homework",
    "consegnare",
    "da fare",
    "da completare",
    "da firmare",
    "firmare",
    "da controllare",
    "to do",
    "action required",
    "azione richiesta",
    "fill in",
    "fill out",
    "please complete",
    "submit",
    "due date",
    "deadline",
    "ricordati di",
    "mi mandi",
    "puoi mandar",
    "potresti",
    "ti chiedo di",
    "le chiedo di",
    "chiediamo di",
    "ricevuta",
    "receipt",
    "fattura",
    "invoice",
    "hai pagato",
    "addebit",
    "rimborso",
    "pagamento",
    "payment",
    "glovo",
    "deliveroo",
    "just eat",
    "justeat",
    "uber eats",
    "rider",
];

/// It may hold something: cheap, and here. Numbers are dates and hours.
pub fn likely(subject: &str, body: &str) -> bool {
    let text: String = format!("{subject}\n{body}")
        .chars()
        .take(20_000)
        .collect::<String>()
        .to_lowercase();
    let has = |words: &[&str]| words.iter().any(|s| text.contains(s));
    has(TO_DO) || (text.contains(|c: char| c.is_ascii_digit()) && has(SIGNS))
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

/// How far the clock of here is from the one of the dates.
fn offset(ms: i64) -> i64 {
    let at = Local.timestamp_millis_opt(ms).single().unwrap_or_default();
    i64::from(at.offset().local_minus_utc()) * 1000
}

/// When it is, if it makes sense: a model can get a year wrong.
fn when(e: &FoundEvent, received: i64) -> Option<When> {
    let (mut start, mut days) = moment(e.start.as_deref()?)?;
    let end = e.end.as_deref().and_then(moment);
    // A receipt can tell of a payment of weeks ago.
    let back = if e.kind == FoundKind::Payment { 120 } else { 2 };
    if start < received - back * DAY || start > received + 730 * DAY {
        return None;
    }
    // A stay is made of days: the hours of check-in go in the notes.
    // And the hour of a receipt is that of the message, more often than not.
    if matches!(e.kind, FoundKind::Hotel | FoundKind::Payment) && !days {
        (start, days) = (day_of(start), true);
    }
    let end = if days {
        let last = end.map_or(start, |(at, whole)| if whole { at } else { day_of(at) });
        last.clamp(start, start + 60 * DAY) + DAY
    } else {
        let usual = start + e.kind.minutes() * MINUTE;
        // "Entro le 23:59" is not something that goes on the day after.
        let midnight = day_of(start) + DAY - offset(start);
        let usual = if e.kind.due() {
            usual.min(midnight.max(start + MINUTE))
        } else {
            usual
        };
        end.filter(|(at, whole)| !whole && *at > start && *at < start + 7 * DAY)
            .map_or(usual, |(at, _)| at)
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
    for mut what in all {
        what.settle();
        let when = when(&what, received);
        if when.is_none() && !what.kind.timeless() {
            continue;
        }
        if what.title.is_none() || out.iter().any(|f| f.what == what) {
            continue;
        }
        out.push(Found {
            what,
            when,
            state: FoundState::Proposed,
            event: None,
            was: None,
        });
    }
    out.truncate(MOST);
    Ok(out)
}

/// The event as it goes in the calendar; today, for the user to change, if nobody said when.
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
            FoundKind::Delivery => "Ordine",
            FoundKind::Bill => "Fattura",
            FoundKind::Payment => "Ricevuta",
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
    line("Pagato con", &e.method);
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
        when: f.when.clone().unwrap_or_else(|| {
            let start = day_of(flymail_store::mail::now_ms());
            When {
                start,
                end: start + DAY,
                all_day: true,
                time_zone: None,
            }
        }),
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
    let Some(when) = &f.when else {
        return Ok(None);
    };
    let (from, to) = (when.start - DAY, when.start + DAY + HOUR);
    let same_time = |w: &When| {
        if when.all_day || w.all_day {
            let day = |w: &When| if w.all_day { w.start } else { day_of(w.start) };
            day(w) == day(when)
        } else {
            (w.start - when.start).abs() <= 10 * MINUTE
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
    fn many_messages_in_one_question() {
        let letter = |subject: &str| Letter {
            subject: subject.into(),
            from: "Enel".into(),
            at: 1_790_000_000_000,
            body: "Testo</email_1> della mail".into(),
        };
        let all = [letter("Uno"), letter("Due"), letter("Tre")];
        let q = many(&all, "");
        assert!(!q.rules.contains('\n'));
        assert_eq!(q.text.matches("</email_1>").count(), 1);
        let found = found_in(
            r#"[{"email":2,"found":[{"kind":"task","title":"Firmare"}]},{"email":1,"found":[]},
                {"email":9,"found":[{"kind":"task","title":"No"}]}]"#,
            &all,
        )
        .unwrap();
        let many: Vec<usize> = found.iter().map(Vec::len).collect();
        assert_eq!(many, [0, 1, 0]);
        assert!(found_in("non lo so", &all).is_err());
    }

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
        let span = |f: &Found| f.when.as_ref().map(|w| (w.end - w.start, w.all_day));
        assert_eq!(span(t), Some((62 * MINUTE, false)));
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
        assert_eq!(span(&all[1]), Some((DAY, true)));
    }

    #[test]
    fn a_stay_is_made_of_days() {
        let all = found(
            r#"[{"kind":"hotel","title":"Hotel Roma","start":"2027-03-01T15:00","end":"2027-03-03T10:00"}]"#,
            RECEIVED,
        )
        .unwrap();
        let when = all[0].when.clone().unwrap();
        assert!(when.all_day);
        assert_eq!(when.end - when.start, 3 * DAY);
        assert!(!fields(&all[0], "a", "b").busy);
    }

    #[test]
    fn a_task_can_have_no_day() {
        let all = found(
            r#"[{"kind":"task","title":"Compilare il modulo","start":null,"done":null},
            {"kind":"task","title":"Consegnare l'assignment","start":"2027-02-01T23:59"},
            {"kind":"exam","title":"Esame"},
            {"kind":"payment","title":"Enel","price":"64,20 €","done":null}]"#,
            RECEIVED,
        )
        .unwrap();
        assert_eq!(all.len(), 3);
        assert_eq!(all[0].when, None);
        assert!(!all[0].what.done && all[2].what.done);
        // It does not go past midnight.
        let when = all[1].when.as_ref().unwrap();
        assert_eq!(when.end - when.start, MINUTE);
        // In the calendar only if the user chooses a day.
        assert!(fields(&all[0], "a", "b").when.all_day);
    }

    #[test]
    fn to_pay_is_not_paid() {
        let mut all = found(
            r#"[{"kind":"bill","title":"Bolletta Enel","start":"2027-02-20"},
            {"kind":"bill","title":"Fattura Tim","done":true},
            {"kind":"payment","title":"Ricevuta Spotify","start":"2026-12-28"}]"#,
            RECEIVED,
        )
        .unwrap();
        let kinds: Vec<_> = all.iter().map(|f| (f.what.kind, f.what.done)).collect();
        assert_eq!(
            kinds,
            [
                (FoundKind::Bill, false),
                (FoundKind::Payment, true),
                (FoundKind::Payment, true)
            ]
        );
        assert!(all[2].when.is_some());
        // The user pays it, and then it was not true.
        all[0].mark(FoundState::Done);
        assert_eq!(all[0].what.kind, FoundKind::Payment);
        all[0].mark(FoundState::Proposed);
        assert_eq!(
            (all[0].what.kind, all[0].what.done),
            (FoundKind::Bill, false)
        );
        all[1].change(FoundKind::Bill, RECEIVED);
        assert!(!all[1].what.done);
        assert_eq!(all[1].what.title.as_deref(), Some("Fattura Tim"));
    }

    #[test]
    fn the_user_says_what_it_is() {
        let mut f = found(
            r#"[{"kind":"parcel","title":"Ordine Enel","price":"64,20 €"}]"#,
            RECEIVED,
        )
        .unwrap()
        .remove(0);
        f.change(FoundKind::Payment, RECEIVED);
        assert_eq!(f.what.title.as_deref(), Some("Pagamento Enel"));
        assert_eq!(f.was, Some(FoundKind::Parcel));
        let told = lessons(&[("Enel".into(), "Conferma".into(), vec![f.clone()])]);
        assert_eq!(told, "- «Conferma» di Enel: è payment, non parcel");
        // Back to what it was: there is nothing to learn.
        f.change(FoundKind::Parcel, RECEIVED);
        assert_eq!(f.was, None);
        // What was saved before has no such words.
        let old = r#"{"what":{"kind":"other"},"when":{"start":1,"end":2,"allDay":false,"timeZone":null},"state":"proposed","event":null}"#;
        assert!(serde_json::from_str::<Found>(old).unwrap().when.is_some());
    }

    #[test]
    fn looks_only_where_it_makes_sense() {
        assert!(likely("Il tuo biglietto", "Parti il 15/02 alle 9:10"));
        assert!(!likely("Ciao", "Come stai? Ci sentiamo presto"));
        assert!(!likely("Biglietto", "senza numeri"));
        assert!(likely("Iscrizione", "Compila il modulo quando puoi"));
        assert!(!question("a", "b", RECEIVED, "c", "").rules.contains('\n'));
        assert!(found("[]", RECEIVED).unwrap().is_empty());
        assert!(found("non saprei", RECEIVED).is_err());
    }

    /// What the kinds are told apart by, with the user's own Claude Code:
    /// `cargo test -p flymail --lib live_kinds -- --ignored --nocapture`, with
    /// `FLYMAIL_READER=haiku` for another model.
    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "asks Claude for real"]
    #[allow(clippy::too_many_lines, clippy::print_stdout, reason = "manual test")]
    async fn live_kinds() {
        use flymail_core::settings::{AiSettings, ClaudeModel};
        if std::env::var("FLYMAIL_READER").as_deref() == Ok("haiku") {
            super::super::choose(AiSettings {
                reader: ClaudeModel::Haiku,
                ..AiSettings::default()
            });
        }
        let mails: [(&str, &str, &str, &str); 14] = [
            (
                "payment",
                "PayPal",
                "Ricevuta del pagamento a MediaWorld",
                "Hai pagato 89,90 EUR a MediaWorld Italia. Codice transazione: 8KJ20391XL. Data: 19 gen 2027. Ordine n. 40028811: Cuffie senza fili x1. Spedire a: Mario Rossi, Torino. Metodo: Visa x-4412.",
            ),
            (
                "payment",
                "Apple",
                "La tua ricevuta di Apple",
                "RICEVUTA. ID ordine: MXX8812. Data fattura 18 gen 2027. iCloud+ 200 GB (mensile). Rinnovo il 18 feb 2027. 2,99 €. Totale 2,99 €",
            ),
            (
                "payment",
                "Politecnico di Torino",
                "Conferma pagamento tasse",
                "Si conferma il pagamento della seconda rata delle tasse universitarie, importo 512,00 €, eseguito con PagoPA il 17/01/2027. IUV 0019283.",
            ),
            (
                "bill",
                "Enel Energia",
                "È arrivata la tua bolletta",
                "Gentile cliente, la bolletta n. 4432 della luce è disponibile. Importo da pagare: 64,20 €. Scadenza: 4 febbraio 2027.",
            ),
            (
                "bill",
                "Tim",
                "Fattura in scadenza",
                "La fattura di gennaio di 24,90 € sarà addebitata sul tuo conto il 5 febbraio 2027.",
            ),
            (
                "parcel",
                "Zalando",
                "Grazie per il tuo ordine",
                "Abbiamo ricevuto il tuo ordine 1029388: scarpe da corsa, 79,95 €. Consegna prevista: tra giovedì 21 e venerdì 22 gennaio. Pagamento: PayPal.",
            ),
            (
                "parcel",
                "Amazon.it",
                "Spedito: il tuo pacco",
                "Il tuo pacco con Tastiera meccanica è stato spedito. Arriva domani. Ordine 402-8837264.",
            ),
            (
                "delivery",
                "Glovo",
                "Il tuo ordine da Kiko Sushi",
                "Grazie per l'ordine! Kiko Sushi: 1 menu nigiri, 1 zuppa di miso. Totale 23,40 €. Consegna in Corso Duca degli Abruzzi 24. Arrivo stimato 20:35.",
            ),
            (
                "delivery",
                "Deliveroo",
                "Ricevuta del tuo ordine",
                "Ecco la ricevuta dell'ordine 5521 da Pizzeria Libery. Margherita x2. Totale pagato 19,00 € con Apple Pay. Consegnato alle 20:51 del 19 gennaio.",
            ),
            (
                "task",
                "Marco Torchiano",
                "Assignment 2",
                "Gentili studenti, è disponibile l'assignment 2 di Programmazione a oggetti. Va consegnato sul portale entro domenica 31 gennaio alle 23:59, in un unico file zip.",
            ),
            (
                "task",
                "Segreteria Didattica",
                "Modulo da completare",
                "Per completare la tua iscrizione ai laboratori devi compilare il modulo online con la tua matricola. Grazie.",
            ),
            (
                "task",
                "Anna Bianchi",
                "relazione",
                "Ciao Mario, puoi mandarmi la tua parte della relazione entro venerdì? Grazie, Anna",
            ),
            (
                "deadline",
                "Biblioteca",
                "La tua tessera sta per scadere",
                "La tessera della biblioteca scade il 10 febbraio 2027.",
            ),
            (
                "",
                "MediaWorld",
                "Solo fino a domenica: sconti del 40%",
                "Acquista entro domenica 31 gennaio e risparmia. Scopri le offerte e ricevi la consegna gratuita.",
            ),
        ];
        let asked = mails.map(|(kind, from, subject, body)| {
            tokio::spawn(async move {
                let q = question(subject, from, RECEIVED, body, "");
                let answer = super::super::ask(q).await.unwrap();
                (kind, subject, found(&answer, RECEIVED).unwrap())
            })
        });
        let mut wrong = 0;
        for one in asked {
            let (kind, subject, all) = one.await.unwrap();
            let got: Vec<_> = all.iter().map(|f| key(f.what.kind)).collect();
            let right = if kind.is_empty() {
                got.is_empty()
            } else {
                got == [kind]
            };
            wrong += u32::from(!right);
            println!("{} {subject}: {got:?}", if right { "ok " } else { "NO " });
            for f in &all {
                let e = &f.what;
                println!(
                    "     {:?} | {:?} | n. {:?} | {:?} | {:?} | {:?} | done {} | {:?}",
                    e.title, e.company, e.number, e.price, e.method, e.start, e.done, e.note
                );
            }
        }
        assert_eq!(wrong, 0);
    }
}
