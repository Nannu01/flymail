//! Mail search (`docs/DATA_MODEL.md` §3.3): free words go to FTS5, operators such as
//! `from:` or `has:pdf` become filters, and everything runs as one SQL query.
//!
//! A query is a list of **groups** joined by AND; a group holds the alternatives written with
//! `OR` (`a OR b c` means `(a OR b) AND c`, as in Gmail). User text never reaches the SQL
//! string: it is always a bound parameter, and inside FTS5 a quoted phrase.

use flymail_core::mail::{AttachmentKind, Category};
use rusqlite::Connection;
use rusqlite::types::Value;

use crate::StoreError;
use crate::mail::{ThreadRow, threads_by_id};

type Result<T> = std::result::Result<T, StoreError>;

const DAY_MS: i64 = 86_400_000;

/// One thing the query asks for.
#[derive(Debug, Clone, PartialEq)]
enum Cond {
    /// An FTS5 expression.
    Text(String),
    /// A condition on `messages m`, with its parameters.
    Sql(String, Vec<Value>),
}

#[derive(Debug, Clone, PartialEq)]
struct Term {
    cond: Cond,
    negated: bool,
}

/// An operator the parser understood, as typed (the UI shows it as a chip).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Filter {
    pub raw: String,
    pub operator: String,
    pub value: String,
    pub negated: bool,
}

/// A parsed query.
#[derive(Debug, Clone, Default)]
pub struct Search {
    groups: Vec<Vec<Term>>,
    pub filters: Vec<Filter>,
    /// Operators with a value that makes no sense (`before:domani`), left out of the search.
    pub ignored: Vec<String>,
    /// The query names a folder itself: do not hide spam and trash.
    names_folder: bool,
    /// Only the mail of these accounts.
    pub accounts: Option<Vec<i64>>,
}

/// One page of results: threads, most recent match first.
#[derive(Debug, Clone)]
pub struct SearchPage {
    pub threads: Vec<ThreadRow>,
    /// Where the next page starts, if there is one.
    pub next: Option<(i64, i64)>,
}

impl Search {
    /// Nothing to look for (empty text, or only operators that were ignored).
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.groups.is_empty()
    }

    /// Parses a query. `now` (ms) anchors `newer_than:` and `older_than:`.
    #[must_use]
    pub fn parse(input: &str, now: i64) -> Self {
        let mut out = Self::default();
        let mut join_next = false;
        for token in tokens(input) {
            if token.raw == "OR" {
                join_next = !out.groups.is_empty();
                continue;
            }
            let cond = match &token.operator {
                Some(op) => match operator(op, &token.value, now) {
                    Operator::Cond(c) => {
                        if matches!(op.as_str(), "in" | "label" | "etichetta") {
                            out.names_folder = true;
                        }
                        out.filters.push(Filter {
                            raw: token.raw.clone(),
                            operator: op.clone(),
                            value: token.value.clone(),
                            negated: token.negated,
                        });
                        Some(c)
                    }
                    Operator::BadValue => {
                        out.ignored.push(token.raw.clone());
                        None
                    }
                    // `12:30` or `re:invito`: not an operator, just text.
                    Operator::Unknown => text(None, &format!("{op}:{}", token.value), token.quoted),
                },
                None => text(None, &token.value, token.quoted),
            };
            let Some(cond) = cond else { continue };
            let term = Term {
                cond,
                negated: token.negated,
            };
            match out.groups.last_mut() {
                Some(group) if join_next => group.push(term),
                _ => out.groups.push(vec![term]),
            }
            join_next = false;
        }
        out
    }

    /// Splits the query into one FTS5 expression (when possible) and SQL conditions.
    fn compile(&self) -> (Option<String>, Vec<String>, Vec<Value>) {
        const IN_TEXT: &str = "m.id IN (SELECT rowid FROM messages_fts WHERE messages_fts MATCH ?)";
        let mut fts: Vec<String> = Vec::new();
        let mut sql = Vec::new();
        let mut args = Vec::new();
        for group in &self.groups {
            let only_text: Option<Vec<&str>> = group
                .iter()
                .map(|t| match &t.cond {
                    Cond::Text(q) if !t.negated => Some(q.as_str()),
                    _ => None,
                })
                .collect();
            if let Some(alternatives) = only_text {
                fts.push(format!("({})", alternatives.join(" OR ")));
                continue;
            }
            let mut any = Vec::new();
            for t in group {
                let one = match &t.cond {
                    Cond::Text(q) => {
                        args.push(q.clone().into());
                        IN_TEXT.to_owned()
                    }
                    Cond::Sql(c, a) => {
                        args.extend(a.iter().cloned());
                        c.clone()
                    }
                };
                any.push(if t.negated {
                    format!("NOT ({one})")
                } else {
                    format!("({one})")
                });
            }
            sql.push(format!("({})", any.join(" OR ")));
        }
        let fts = (!fts.is_empty()).then(|| fts.join(" AND "));
        (fts, sql, args)
    }

    /// Runs the search over every account.
    pub fn run(
        &self,
        conn: &Connection,
        after: Option<(i64, i64)>,
        limit: u32,
    ) -> Result<SearchPage> {
        if self.is_empty() {
            return Ok(SearchPage {
                threads: Vec::new(),
                next: None,
            });
        }
        let limit = limit.clamp(1, 500);
        let (fts, mut conds, mut args) = self.compile();
        if !self.names_folder {
            conds.push(
                "m.id NOT IN (SELECT mf.message_id FROM message_folders mf
                   JOIN folders f ON f.id = mf.folder_id WHERE f.role IN ('trash', 'spam'))"
                    .into(),
            );
        }
        conds.push("m.account_id IN (SELECT id FROM accounts WHERE use_mail)".into());
        if let Some(only) = &self.accounts {
            conds.push("m.account_id IN (SELECT value FROM json_each(?))".into());
            args.push(serde_json::to_string(only)?.into());
        }
        // CROSS JOIN fixes the order: the text index first, then the messages it found.
        let from = if let Some(q) = fts {
            conds.insert(0, "messages_fts MATCH ?".into());
            args.insert(0, q.into());
            "messages_fts CROSS JOIN messages m ON m.id = messages_fts.rowid"
        } else {
            "messages m"
        };
        let mut sql = format!(
            "SELECT m.thread_id, MAX(m.received_at) AS at FROM {from} WHERE {} GROUP BY m.thread_id",
            conds.join(" AND ")
        );
        if let Some((at, id)) = after {
            sql.push_str(" HAVING (at, m.thread_id) < (?, ?)");
            args.push(at.into());
            args.push(id.into());
        }
        sql.push_str(" ORDER BY at DESC, m.thread_id DESC LIMIT ?");
        args.push(i64::from(limit + 1).into());
        let mut hits: Vec<(i64, i64)> = conn
            .prepare_cached(&sql)?
            .query_map(rusqlite::params_from_iter(args), |r| {
                Ok((r.get(0)?, r.get(1)?))
            })?
            .collect::<rusqlite::Result<_>>()?;
        let more = hits.len() > limit as usize;
        hits.truncate(limit as usize);
        let next = hits.last().filter(|_| more).map(|&(id, at)| (at, id));
        let ids: Vec<i64> = hits.into_iter().map(|(id, _)| id).collect();
        Ok(SearchPage {
            threads: threads_by_id(conn, &ids)?,
            next,
        })
    }
}

// ---------------------------------------------------------------------------------------------
// Tokens

#[derive(Debug, PartialEq, Eq)]
struct Token {
    raw: String,
    operator: Option<String>,
    value: String,
    quoted: bool,
    negated: bool,
}

/// Splits on spaces outside quotes and reads `-`, `operator:` and `"…"`.
fn tokens(input: &str) -> Vec<Token> {
    let mut raw_tokens = Vec::new();
    let mut current = String::new();
    let mut in_quotes = false;
    for c in input.chars() {
        // Typographic quotes come with text pasted from documents.
        let c = if matches!(c, '“' | '”') { '"' } else { c };
        if c == '"' {
            in_quotes = !in_quotes;
        }
        if c.is_whitespace() && !in_quotes {
            if !current.is_empty() {
                raw_tokens.push(std::mem::take(&mut current));
            }
        } else {
            current.push(c);
        }
    }
    if !current.is_empty() {
        raw_tokens.push(current);
    }
    raw_tokens
        .into_iter()
        .map(|raw| {
            let (negated, body) = match raw.strip_prefix('-') {
                Some(rest) if !rest.is_empty() => (true, rest),
                _ => (false, raw.as_str()),
            };
            let (operator, value) = match body.split_once(':') {
                Some((op, value))
                    if !op.is_empty() && op.chars().all(|c| c.is_alphabetic() || c == '_') =>
                {
                    (Some(op.to_lowercase()), value)
                }
                _ => (None, body),
            };
            Token {
                quoted: value.starts_with('"'),
                value: value.replace('"', "").trim().to_owned(),
                operator,
                negated,
                raw,
            }
        })
        .collect()
}

/// An FTS5 phrase for `value`, in one column or in all; `None` if it has no letters or digits.
/// Words match by prefix while typing (`fatt` finds "fattura"); quoted phrases match exactly.
fn text(column: Option<&str>, value: &str, exact: bool) -> Option<Cond> {
    if !value.chars().any(char::is_alphanumeric) {
        return None;
    }
    let phrase = format!("\"{}\"", value.replace('"', "\"\""));
    let star = if exact { "" } else { "*" };
    Some(Cond::Text(match column {
        Some(c) => format!("{c} : {phrase}{star}"),
        None => format!("{phrase}{star}"),
    }))
}

// ---------------------------------------------------------------------------------------------
// Operators

enum Operator {
    Cond(Cond),
    BadValue,
    Unknown,
}

fn operator(op: &str, value: &str, now: i64) -> Operator {
    let cond = match op {
        "from" | "da" => text(Some("from_text"), value, false),
        "to" | "a" => text(Some("to_text"), value, false),
        "subject" | "oggetto" => text(Some("subject"), value, false),
        "filename" | "file" => text(Some("attachments"), value, false),
        "cc" => (!value.is_empty()).then(|| {
            Cond::Sql(
                "m.cc_list LIKE '%' || ? || '%' ESCAPE '\\'".into(),
                vec![like(value).into()],
            )
        }),
        "has" | "ha" => has(value),
        "is" | "è" => is(value),
        "in" => folder(value),
        "label" | "etichetta" => named_folder(value),
        "account" => (!value.is_empty()).then(|| {
            Cond::Sql(
                "m.account_id IN (SELECT id FROM accounts
                   WHERE label LIKE '%' || ? || '%' ESCAPE '\\' OR email LIKE '%' || ? || '%' ESCAPE '\\')"
                    .into(),
                vec![like(value).into(), like(value).into()],
            )
        }),
        "category" | "categoria" => category(value).map(|c| {
            Cond::Sql(
                "m.category = ?".into(),
                vec![c.as_str().to_owned().into()],
            )
        }),
        "card" | "tipo" => found_kinds(value).map(|k| {
            let kinds = serde_json::json!(k).to_string();
            Cond::Sql(FOUND.into(), vec![kinds.into()])
        }),
        "before" | "prima" => date(value).map(|d| at("<", LOCAL_MIDNIGHT, d.into())),
        "after" | "dopo" => date(value).map(|d| at(">=", LOCAL_MIDNIGHT, d.into())),
        "older_than" => age(value).map(|ms| at("<", "?", (now - ms).into())),
        "newer_than" => age(value).map(|ms| at(">=", "?", (now - ms).into())),
        "larger" | "smaller" => size(value).map(|bytes| {
            let cmp = if op == "larger" { ">" } else { "<" };
            Cond::Sql(format!("m.size_bytes {cmp} ?"), vec![bytes.into()])
        }),
        _ => return Operator::Unknown,
    };
    cond.map_or(Operator::BadValue, Operator::Cond)
}

/// A `YYYY-MM-DD` parameter as the ms of that midnight in the computer's time zone (SQLite
/// knows the daylight saving rules of the date).
const LOCAL_MIDNIGHT: &str = "CAST(strftime('%s', ?, 'utc') AS INTEGER) * 1000";

fn at(cmp: &str, expr: &str, value: Value) -> Cond {
    Cond::Sql(format!("m.received_at {cmp} {expr}"), vec![value])
}

fn like(value: &str) -> String {
    value
        .replace('\\', "\\\\")
        .replace('%', "\\%")
        .replace('_', "\\_")
}

fn has(value: &str) -> Option<Cond> {
    let value = value.to_lowercase();
    let kind = match value.as_str() {
        "attachment" | "attachments" | "allegato" | "allegati" => {
            return Some(Cond::Sql("m.has_attachments = 1".into(), vec![]));
        }
        "invite" | "invito" => {
            return Some(Cond::Sql("m.has_calendar_invite = 1".into(), vec![]));
        }
        "immagine" | "immagini" | "images" => AttachmentKind::Image,
        "documento" | "doc" | "docx" | "word" => AttachmentKind::Document,
        "foglio" | "xls" | "xlsx" | "excel" => AttachmentKind::Spreadsheet,
        "presentazione" | "ppt" | "pptx" => AttachmentKind::Presentation,
        "archivio" | "zip" => AttachmentKind::Archive,
        "codice" => AttachmentKind::Code,
        other => AttachmentKind::parse(other)?,
    };
    Some(Cond::Sql(
        "EXISTS (SELECT 1 FROM attachments a WHERE a.message_id = m.id AND a.is_inline = 0
                   AND a.kind = ?)"
            .into(),
        vec![kind.as_str().to_owned().into()],
    ))
}

fn is(value: &str) -> Option<Cond> {
    let sql = match value.to_lowercase().as_str() {
        "unread" | "nonletto" | "nonletti" | "daleggere" => "m.is_read = 0",
        "read" | "letto" | "letti" => "m.is_read = 1",
        "starred" | "speciale" | "speciali" => "m.is_starred = 1",
        "draft" | "bozza" => "m.is_draft = 1",
        "answered" | "risposto" => "m.is_answered = 1",
        _ => return None,
    };
    Some(Cond::Sql(sql.into(), vec![]))
}

const IN_FOLDER: &str = "m.id IN (SELECT mf.message_id FROM message_folders mf
    JOIN folders f ON f.id = mf.folder_id WHERE ";

/// `in:` takes a role in English or Italian, or a folder name.
fn folder(value: &str) -> Option<Cond> {
    let role = match value.to_lowercase().as_str() {
        "inbox" | "arrivo" | "posta in arrivo" => "inbox",
        "sent" | "inviati" | "inviata" | "posta inviata" => "sent",
        "drafts" | "draft" | "bozze" => "drafts",
        "trash" | "cestino" => "trash",
        "spam" => "spam",
        "archive" | "archivio" => "archive",
        "starred" | "speciali" => "starred",
        "important" | "importanti" => "important",
        "all" | "anywhere" | "tutti" | "ovunque" => {
            return Some(Cond::Sql("1".into(), vec![]));
        }
        _ => return named_folder(value),
    };
    Some(Cond::Sql(
        format!("{IN_FOLDER} f.role = ?)"),
        vec![role.to_owned().into()],
    ))
}

/// A label by name; nested labels also match by their last part (`Lavoro/Progetti`).
fn named_folder(value: &str) -> Option<Cond> {
    if value.is_empty() {
        return None;
    }
    Some(Cond::Sql(
        format!("{IN_FOLDER} f.name LIKE ? ESCAPE '\\' OR f.name LIKE '%/' || ? ESCAPE '\\')"),
        vec![like(value).into(), like(value).into()],
    ))
}

/// What the AI recognized in the message (`message_events`), but for what the user put away.
const FOUND: &str = "EXISTS (SELECT 1 FROM message_events e, json_each(e.found) f
    WHERE e.message_id = m.id AND json_extract(f.value, '$.what.kind') IN (SELECT value FROM json_each(?))
      AND json_extract(f.value, '$.state') <> 'dismissed')";

/// The kinds of cards as one looks for them: "biglietti" are those of a train and of a concert.
/// The name in the app, the one in Italian, the kinds.
pub const FOUND_GROUPS: &[(&str, &str, &[&str])] = &[
    ("todo", "dafare", &["task", "deadline"]),
    ("expenses", "spese", &["bill", "payment"]),
    ("deliveries", "consegne", &["parcel", "delivery"]),
    (
        "tickets",
        "biglietti",
        &["train", "flight", "bus", "ferry", "show", "cinema", "sport"],
    ),
    ("bookings", "prenotazioni", &["hotel", "restaurant", "car"]),
    (
        "plans",
        "impegni",
        &["exam", "lesson", "meeting", "health", "other"],
    ),
];

/// What `card:` asks for: a group, or a kind alone.
fn found_kinds(value: &str) -> Option<Vec<&'static str>> {
    let name = value.to_lowercase();
    FOUND_GROUPS
        .iter()
        .find(|(id, it, _)| name == *id || name == *it)
        .map(|(_, _, kinds)| kinds.to_vec())
        .or_else(|| found_kind(&name).map(|k| vec![k]))
}

/// `card:treno`: the kinds of `src-tauri/src/ai/events.rs`, by the name they have in the app.
fn found_kind(value: &str) -> Option<&'static str> {
    Some(match value {
        "train" | "treno" | "treni" => "train",
        "flight" | "volo" | "voli" => "flight",
        "bus" | "autobus" | "pullman" => "bus",
        "ferry" | "traghetto" | "traghetti" => "ferry",
        "car" | "auto" | "noleggio" => "car",
        "hotel" | "soggiorno" | "soggiorni" => "hotel",
        "restaurant" | "ristorante" | "ristoranti" => "restaurant",
        "parcel" | "consegna" | "ordine" | "ordini" | "pacco" | "pacchi" => "parcel",
        "delivery" | "cibo" | "asporto" => "delivery",
        "show" | "spettacolo" | "spettacoli" | "concerto" | "concerti" => "show",
        "cinema" => "cinema",
        "sport" => "sport",
        "health" | "salute" | "visita" | "visite" => "health",
        "meeting" | "incontro" | "incontri" | "riunione" | "riunioni" => "meeting",
        "exam" | "esame" | "esami" => "exam",
        "lesson" | "lezione" | "lezioni" => "lesson",
        "deadline" | "scadenza" | "scadenze" => "deadline",
        "bill" | "bills" | "dapagare" | "da-pagare" | "bolletta" | "bollette" => "bill",
        "payment" | "pagamento" | "pagamenti" | "ricevuta" | "ricevute" => "payment",
        "task" | "tasks" | "attività" | "compito" | "compiti" => "task",
        "other" | "evento" | "eventi" => "other",
        _ => return None,
    })
}

fn category(value: &str) -> Option<Category> {
    match value.to_lowercase().as_str() {
        "persone" => Some(Category::People),
        "comunicazioni" => Some(Category::Communications),
        "notifiche" => Some(Category::Notifications),
        "newsletter" => Some(Category::Newsletters),
        other => Category::parse(other),
    }
}

/// `2026-01-31`, `2026/01/31` or `31/01/2026`, normalized to `YYYY-MM-DD`.
fn date(value: &str) -> Option<String> {
    let parts: Vec<&str> = value.split(['-', '/', '.']).collect();
    let (year, month, day) = match parts[..] {
        [y, m, d] if y.len() == 4 => (y, m, d),
        [d, m, y] if y.len() == 4 => (y, m, d),
        _ => return None,
    };
    let (y, m, d): (u32, u32, u32) = (year.parse().ok()?, month.parse().ok()?, day.parse().ok()?);
    let leap = (y % 4 == 0 && y % 100 != 0) || y % 400 == 0;
    let days = match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => return None,
    };
    (1..=days)
        .contains(&d)
        .then(|| format!("{y:04}-{m:02}-{d:02}"))
}

/// `7d`, `2w`, `3m`, `1y` (also `g`, `s`, `a` in Italian) in milliseconds. A month is 30 days
/// and a year 365.
fn age(value: &str) -> Option<i64> {
    let unit = value.chars().last()?;
    let n: i64 = value[..value.len() - unit.len_utf8()].parse().ok()?;
    let days = match unit.to_ascii_lowercase() {
        'd' | 'g' => 1,
        'w' | 's' => 7,
        'm' => 30,
        'y' | 'a' => 365,
        _ => return None,
    };
    (0..=36_500).contains(&n).then_some(n * days * DAY_MS)
}

/// `5M`, `100K`, `1G` or plain bytes.
fn size(value: &str) -> Option<i64> {
    let v = value.to_lowercase();
    let v = v.strip_suffix('b').unwrap_or(&v);
    let (digits, unit) = match v.chars().last()? {
        'k' => (&v[..v.len() - 1], 1024),
        'm' => (&v[..v.len() - 1], 1024 * 1024),
        'g' => (&v[..v.len() - 1], 1024 * 1024 * 1024),
        _ => (v, 1),
    };
    let n: i64 = digits.parse().ok()?;
    (n >= 0).then(|| n.checked_mul(unit)).flatten()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fts(q: &str) -> Option<String> {
        Search::parse(q, 0).compile().0
    }

    #[test]
    fn words_phrases_and_columns_become_fts() {
        assert_eq!(
            fts("fattura luce").unwrap(),
            "(\"fattura\"*) AND (\"luce\"*)"
        );
        assert_eq!(fts("\"conto corrente\"").unwrap(), "(\"conto corrente\")");
        assert_eq!(
            fts("from:mario.rossi@x.it").unwrap(),
            "(from_text : \"mario.rossi@x.it\"*)"
        );
        assert_eq!(fts("a OR b c").unwrap(), "(\"a\"* OR \"b\"*) AND (\"c\"*)");
        // Not operators: times, prefixes, punctuation.
        assert_eq!(fts("12:30").unwrap(), "(\"12:30\"*)");
        assert_eq!(fts("re:invito").unwrap(), "(\"re:invito\"*)");
        assert_eq!(fts("- !!"), None);
    }

    #[test]
    fn user_text_stays_a_parameter() {
        let s = Search::parse("cc:a'%_ label:x'); -bozza has:pdf", 0);
        let (fts, sql, args) = s.compile();
        assert_eq!(fts, None);
        let sql = sql.join(" ");
        assert!(!sql.contains("a'%") && !sql.contains("x'") && !sql.contains("bozza"));
        assert_eq!(sql.matches('?').count(), args.len());
        assert!(args.contains(&"a'\\%\\_".to_owned().into()));
        // A quote typed by the user cannot close the FTS phrase.
        assert_eq!(
            text(None, "a\" OR b", true),
            Some(Cond::Text("\"a\"\" OR b\"".into()))
        );
    }

    #[test]
    fn dates_ages_and_sizes() {
        assert_eq!(date("2026-01-31").as_deref(), Some("2026-01-31"));
        assert_eq!(date("31/1/2026").as_deref(), Some("2026-01-31"));
        assert_eq!(date("2026-02-30"), None);
        assert_eq!(date("domani"), None);
        assert_eq!(age("7d"), Some(7 * DAY_MS));
        assert_eq!(age("è"), None);
        assert_eq!(size("5M"), Some(5 * 1024 * 1024));
        assert_eq!(size("100kb"), Some(100 * 1024));
        assert_eq!(size("tanto"), None);
    }

    #[test]
    fn filters_and_mistakes_are_reported() {
        let s = Search::parse("FROM:mario -is:unread before:domani ciao", 0);
        let ops: Vec<_> = s
            .filters
            .iter()
            .map(|f| (f.operator.as_str(), f.negated))
            .collect();
        assert_eq!(ops, [("from", false), ("is", true)]);
        assert_eq!(s.ignored, ["before:domani"]);
        assert!(!s.is_empty());
        assert!(Search::parse("before:domani", 0).is_empty());
        assert_eq!(
            Search::parse("card:treni card:boh", 0).ignored,
            ["card:boh"]
        );
    }
}
