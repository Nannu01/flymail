//! What the app learns from the corrections of the user (`docs/ARCHITECTURE.md` §4.7): the
//! category of a message, and what is spam. Local, readable and reversible: every lesson is a
//! row the user can see and delete.

use std::collections::BTreeSet;

use flymail_core::mail::{Category, CategorySource};
use rusqlite::{Connection, OptionalExtension, Transaction, params};

use crate::StoreError;
use crate::mail::now_ms;
use crate::ops::{self, Action, Change, Payload};

type Result<T> = std::result::Result<T, StoreError>;

/// Lessons kept for each sender: the oldest ones make room.
const PER_SENDER: i64 = 30;
/// Words kept of a subject.
const WORDS: usize = 12;

/// "From this sender, with a subject like this: this category."
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Lesson {
    pub id: i64,
    pub sender: String,
    /// See [`subject_words`].
    pub subject: String,
    pub category: Category,
    /// What the classifier had said.
    pub was: Option<Category>,
    pub created_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpamLesson {
    pub sender: String,
    pub spam: bool,
    pub created_at: i64,
}

/// Words that say nothing about the kind of message (Italian and English).
const EMPTY: &[&str] = &[
    "alla", "alle", "agli", "and", "are", "che", "con", "dal", "dalla", "dei", "del", "della",
    "delle", "degli", "for", "from", "fwd", "gli", "has", "have", "hai", "nel", "nella", "non",
    "nostro", "nostra", "our", "per", "più", "sono", "stata", "stato", "sua", "sul", "sulla",
    "suo", "the", "this", "tua", "tue", "tuo", "tuoi", "una", "uno", "was", "with", "you", "your",
];

/// The words of a subject that tell its kind, without numbers, codes and small words: "Il tuo
/// ordine #402-11 è stato spedito" → "ordine spedito".
#[must_use]
pub fn subject_words(subject: &str) -> String {
    let lower = subject.to_lowercase();
    let mut words: Vec<&str> = Vec::new();
    for w in lower.split(|c: char| !c.is_alphanumeric()) {
        if w.chars().count() >= 3
            && !w.chars().any(char::is_numeric)
            && !EMPTY.contains(&w)
            && !words.contains(&w)
        {
            words.push(w);
        }
        if words.len() == WORDS {
            break;
        }
    }
    words.join(" ")
}

/// At least half of the words in common.
fn alike(a: &str, b: &str) -> Option<(usize, usize)> {
    let a: BTreeSet<&str> = a.split_whitespace().collect();
    let b: BTreeSet<&str> = b.split_whitespace().collect();
    let common = a.intersection(&b).count();
    let all = a.union(&b).count();
    (common > 0 && common * 2 >= all).then_some((common, all))
}

/// The category of the lesson with the subject most like this one; the latest among equals.
/// `lessons` are those of the sender, the latest first.
#[must_use]
pub fn by_subject(lessons: &[Lesson], subject: &str) -> Option<Category> {
    let words = subject_words(subject);
    let mut best: Option<(usize, usize, Category)> = None;
    for l in lessons {
        let Some((common, all)) = alike(&l.subject, &words) else {
            continue;
        };
        if best.is_none_or(|(c, a, _)| common * a > c * all) {
            best = Some((common, all, l.category));
        }
    }
    best.map(|(_, _, category)| category)
}

/// The category for a message of a known sender with another subject: what most of the lessons
/// say about the messages the classifier takes for `automatic`. Nothing if they disagree.
#[must_use]
pub fn by_sender(lessons: &[Lesson], automatic: Category) -> Option<Category> {
    let about: Vec<Category> = lessons
        .iter()
        .filter(|l| l.was.is_none_or(|was| was == automatic))
        .map(|l| l.category)
        .collect();
    about
        .iter()
        .copied()
        .find(|c| about.iter().filter(|x| *x == c).count() * 2 > about.len())
}

fn parse_lesson(r: &rusqlite::Row<'_>) -> rusqlite::Result<Lesson> {
    let category: String = r.get(3)?;
    let was: Option<String> = r.get(4)?;
    Ok(Lesson {
        id: r.get(0)?,
        sender: r.get(1)?,
        subject: r.get(2)?,
        category: Category::parse(&category).unwrap_or(Category::People),
        was: was.as_deref().and_then(Category::parse),
        created_at: r.get(5)?,
    })
}

const COLUMNS: &str = "id, sender, subject, category, was, created_at";

/// The lessons about a sender, the latest first.
pub fn of_sender(conn: &Connection, sender: &str) -> Result<Vec<Lesson>> {
    let rows = conn
        .prepare_cached(&format!(
            "SELECT {COLUMNS} FROM lessons WHERE sender = ?1 ORDER BY created_at DESC, id DESC"
        ))?
        .query_map([sender], parse_lesson)?
        .collect::<rusqlite::Result<_>>()?;
    Ok(rows)
}

pub fn list(conn: &Connection) -> Result<Vec<Lesson>> {
    let rows = conn
        .prepare(&format!(
            "SELECT {COLUMNS} FROM lessons ORDER BY created_at DESC, id DESC"
        ))?
        .query_map([], parse_lesson)?
        .collect::<rusqlite::Result<_>>()?;
    Ok(rows)
}

/// Learns that a message has a category. `source` is where its category came from until now.
pub(crate) fn learn(
    tx: &Transaction<'_>,
    sender: &str,
    subject: &str,
    category: Category,
    (current, source): (Category, CategorySource),
) -> Result<()> {
    let was = match source {
        CategorySource::Heuristic | CategorySource::Provider => Some(current),
        // It was a lesson or a rule that said so: the classifier is known from before, if it is.
        CategorySource::User | CategorySource::Rule => {
            of_sender(tx, sender)?.iter().find_map(|l| l.was)
        }
    };
    save(tx, sender, &subject_words(subject), category, was)
}

pub(crate) fn save(
    tx: &Transaction<'_>,
    sender: &str,
    words: &str,
    category: Category,
    was: Option<Category>,
) -> Result<()> {
    tx.execute(
        "INSERT INTO lessons (sender, subject, category, was, created_at) VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT (sender, subject) DO UPDATE SET category = ?3, was = ?4, created_at = ?5",
        params![
            sender,
            words,
            category.as_str(),
            was.map(Category::as_str),
            now_ms()
        ],
    )?;
    tx.execute(
        "DELETE FROM lessons WHERE sender = ?1 AND id NOT IN
           (SELECT id FROM lessons WHERE sender = ?1 ORDER BY created_at DESC, id DESC LIMIT ?2)",
        params![sender, PER_SENDER],
    )?;
    Ok(())
}

pub fn forget(tx: &Transaction<'_>, id: i64) -> Result<bool> {
    Ok(tx.execute("DELETE FROM lessons WHERE id = ?1", [id])? == 1)
}

fn filter(scope: &str) -> &'static str {
    if scope == "domain" {
        "sender LIKE '%@' || ?1"
    } else {
        "sender = ?1"
    }
}

/// "Always" is the last word on a sender or a domain.
pub(crate) fn superseded(tx: &Transaction<'_>, scope: &str, value: &str) -> Result<()> {
    tx.execute(
        &format!("DELETE FROM lessons WHERE {}", filter(scope)),
        [value],
    )?;
    Ok(())
}

/// The lessons about a sender, or about everybody in a domain.
pub(crate) fn about(conn: &Connection, scope: &str, value: &str) -> Result<Vec<Lesson>> {
    let rows = conn
        .prepare(&format!(
            "SELECT {COLUMNS} FROM lessons WHERE {}",
            filter(scope)
        ))?
        .query_map([value], parse_lesson)?
        .collect::<rusqlite::Result<_>>()?;
    Ok(rows)
}

/// Puts the lessons about a sender or a domain back to how they were.
pub(crate) fn restore(
    tx: &Transaction<'_>,
    scope: &str,
    value: &str,
    lessons: &[Lesson],
) -> Result<()> {
    superseded(tx, scope, value)?;
    for l in lessons {
        tx.execute(
            "INSERT INTO lessons (sender, subject, category, was, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                l.sender,
                l.subject,
                l.category.as_str(),
                l.was.map(Category::as_str),
                l.created_at
            ],
        )?;
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Spam

pub fn list_spam(conn: &Connection) -> Result<Vec<SpamLesson>> {
    let rows = conn
        .prepare(
            "SELECT sender, spam, created_at FROM spam_lessons ORDER BY created_at DESC, sender",
        )?
        .query_map([], |r| {
            Ok(SpamLesson {
                sender: r.get(0)?,
                spam: r.get(1)?,
                created_at: r.get(2)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(rows)
}

pub fn forget_spam(tx: &Transaction<'_>, sender: &str) -> Result<bool> {
    Ok(tx.execute("DELETE FROM spam_lessons WHERE sender = ?1", [sender])? == 1)
}

pub(crate) fn save_spam(tx: &Transaction<'_>, sender: &str, spam: bool) -> Result<()> {
    tx.execute(
        "INSERT INTO spam_lessons (sender, spam, created_at) VALUES (?1, ?2, ?3)
         ON CONFLICT (sender) DO UPDATE SET spam = ?2, created_at = ?3",
        params![sender, spam, now_ms()],
    )?;
    Ok(())
}

/// Who wrote the messages of a thread, the latest first, and whether each one is in spam.
/// Without drafts and what the user wrote.
fn writers(conn: &Connection, thread: i64) -> Result<Vec<(String, bool)>> {
    let rows = conn
        .prepare_cached(
            "SELECT m.from_addr, EXISTS (SELECT 1 FROM message_folders mf
                       JOIN folders f ON f.id = mf.folder_id
                       WHERE mf.message_id = m.id AND f.role = 'spam')
             FROM messages m
             WHERE m.thread_id = ?1 AND NOT m.is_draft AND COALESCE(m.from_addr, '') <> ''
               AND NOT EXISTS (SELECT 1 FROM accounts a WHERE lower(a.email) = m.from_addr)
             ORDER BY m.received_at DESC, m.id DESC",
        )?
        .query_map([thread], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    Ok(rows)
}

/// The user is about to do this to some conversations: what it says about their senders. Call
/// it before [`ops::act`], and only for what the user does.
pub fn note_action(tx: &Transaction<'_>, threads: &[i64], action: &Action) -> Result<()> {
    for &thread in threads {
        match action {
            Action::Spam => {
                let Some((sender, false)) = writers(tx, thread)?.into_iter().next() else {
                    continue;
                };
                // Someone the user writes to: the address was forged, or it was a mistake.
                let known: bool = tx.query_row(
                    "SELECT EXISTS (SELECT 1 FROM known_addresses
                                    WHERE email = ?1 AND sent_count > 0)",
                    [&sender],
                    |r| r.get(0),
                )?;
                if known {
                    forget_spam(tx, &sender)?;
                } else {
                    save_spam(tx, &sender, true)?;
                }
            }
            Action::ToInbox | Action::MoveTo(_) => {
                for (sender, in_spam) in writers(tx, thread)? {
                    if in_spam {
                        save_spam(tx, &sender, false)?;
                    }
                }
            }
            _ => {}
        }
    }
    Ok(())
}

/// The user takes back some operations: what they taught about spam goes too.
pub fn note_undo(tx: &Transaction<'_>, operations: &[i64]) -> Result<()> {
    for &id in operations {
        let Some(op) = ops::get(tx, id)? else {
            continue;
        };
        let Payload::SetLabels { changes } = &op.payload else {
            continue;
        };
        for c in changes {
            if c.add.iter().chain(&c.remove).any(|l| l == "SPAM") {
                tx.execute(
                    "DELETE FROM spam_lessons WHERE sender =
                       (SELECT from_addr FROM messages WHERE account_id = ?1 AND remote_id = ?2)",
                    params![op.account_id, c.id],
                )?;
            }
        }
    }
    Ok(())
}

/// A message that has just arrived.
#[derive(Debug, Clone)]
pub struct Arrived {
    /// Its message id on the server.
    pub remote_id: String,
    pub sender: String,
    pub received_at: i64,
    /// The server that received it checked that it comes from who it says.
    pub authenticated: bool,
}

/// Puts new messages where the user has taught: out of the spam the senders that are not, and
/// there the ones that are. Only what arrived after the lesson, and out of the spam only if the
/// sender is not forged. Call it once their folders are saved.
pub fn settle(tx: &Transaction<'_>, account: i64, arrived: &[Arrived]) -> Result<()> {
    let mut changes = Vec::new();
    for m in arrived {
        let lesson: Option<(bool, i64)> = tx
            .prepare_cached("SELECT spam, created_at FROM spam_lessons WHERE sender = ?1")?
            .query_row([m.sender.to_lowercase()], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()?;
        let Some((spam, since)) = lesson else {
            continue;
        };
        if m.received_at <= since || (!spam && !m.authenticated) {
            continue;
        }
        let (from, to) = if spam {
            ("INBOX", "SPAM")
        } else {
            ("SPAM", "INBOX")
        };
        let labels = crate::mail::message_labels(tx, account, &m.remote_id)?.unwrap_or_default();
        if labels.iter().any(|l| l == from) && !labels.iter().any(|l| l == to || l == "TRASH") {
            changes.push(Change {
                id: m.remote_id.clone(),
                add: vec![to.into()],
                remove: vec![from.into()],
                draft: None,
            });
        }
    }
    if !changes.is_empty() {
        ops::apply_changes(tx, account, &changes)?;
        ops::enqueue(tx, account, &Payload::SetLabels { changes }, 0)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lesson(subject: &str, category: Category, was: Option<Category>) -> Lesson {
        Lesson {
            id: 0,
            sender: "a@x.it".into(),
            subject: subject_words(subject),
            category,
            was,
            created_at: 0,
        }
    }

    #[test]
    fn keeps_the_words_that_tell_the_kind() {
        assert_eq!(
            subject_words("Re: Il tuo ordine #402-11AB è stato spedito"),
            "ordine spedito"
        );
        assert_eq!(subject_words("12/2026"), "");
    }

    #[test]
    fn subjects_alike_come_first_then_the_sender() {
        use Category::{Newsletters, Notifications};
        let lessons = [
            lesson(
                "Il tuo ordine 12 è stato spedito",
                Notifications,
                Some(Newsletters),
            ),
            lesson("Offerte della settimana", Newsletters, Some(Notifications)),
        ];
        assert_eq!(
            by_subject(&lessons, "Ordine 99 spedito"),
            Some(Notifications)
        );
        assert_eq!(by_subject(&lessons, "Benvenuto"), None);
        // Another subject: only what was taught about messages taken for the same.
        assert_eq!(by_sender(&lessons, Newsletters), Some(Notifications));
        assert_eq!(by_sender(&lessons, Category::People), None);
        // The lessons disagree: the classifier decides.
        let both = [
            lesson("uno", Notifications, None),
            lesson("due", Newsletters, None),
        ];
        assert_eq!(by_sender(&both, Newsletters), None);
    }
}
