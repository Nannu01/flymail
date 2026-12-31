//! A synthetic mailbox for benchmarks: deterministic, with Italian text, a few hundred senders,
//! threads, labels, attachments and word frequencies that fall off as in real language.
//!
//! No real message is ever used (`docs/perf/`).

use std::collections::BTreeSet;

use flymail_core::mail::{Address, AttachmentKind, Category, CategorySource};

use crate::mail::{self, AttachmentRecord, BodyRecord, LabelRecord, MessageRecord, NewAccount};
use crate::{Store, StoreError};

/// 2026-01-01T00:00:00Z: the newest messages are just before it.
pub const NOW: i64 = 1_767_225_600_000;

const WORDS: &[&str] = &[
    "di",
    "che",
    "il",
    "per",
    "la",
    "non",
    "con",
    "una",
    "sono",
    "alla",
    "questo",
    "messaggio",
    "grazie",
    "ciao",
    "domani",
    "riunione",
    "documento",
    "allegato",
    "lezione",
    "esame",
    "corso",
    "progetto",
    "fattura",
    "ordine",
    "spedizione",
    "conferma",
    "aula",
    "orario",
    "scadenza",
    "relazione",
    "gruppo",
    "laboratorio",
    "consegna",
    "bolletta",
    "pagamento",
    "offerta",
    "sconto",
    "novità",
    "settimana",
    "evento",
    "iscrizione",
    "certificato",
    "tirocinio",
    "tesi",
    "analisi",
    "algoritmo",
    "database",
    "rete",
    "sistema",
    "appunti",
    "biglietto",
    "treno",
    "viaggio",
    "prenotazione",
    "codice",
    "accesso",
    "sicurezza",
    "account",
    "password",
    "aggiornamento",
];

const PEOPLE: &[&str] = &[
    "Mario Rossi",
    "Anna Bianchi",
    "Luca Ferrari",
    "Giulia Romano",
    "Paolo Greco",
    "Sara Conti",
    "Marco Gallo",
    "Elena Costa",
    "Davide Fontana",
    "Chiara Rizzo",
    "Andrea Moretti",
    "Francesca Barbieri",
];

/// A small deterministic generator (xorshift64*): benchmarks must repeat exactly.
#[derive(Debug)]
pub struct Rng(u64);

impl Rng {
    #[must_use]
    pub fn new(seed: u64) -> Self {
        Self(seed | 1)
    }

    /// A number in `0..n`.
    pub fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        let x = self.0.wrapping_mul(0x2545_f491_4f6c_dd1d) >> 33;
        usize::try_from(x).unwrap_or(0) % n.max(1)
    }

    /// Low numbers far more often than high ones, like words in a language.
    fn skewed(&mut self, n: usize) -> usize {
        self.below(n).min(self.below(n)).min(self.below(n))
    }
}

fn sentence(rng: &mut Rng, words: usize) -> String {
    let mut out = String::new();
    for i in 0..words {
        if i > 0 {
            out.push(' ');
        }
        // One word in eight is rare (names, codes), so the index has a long tail.
        if rng.below(8) == 0 {
            out.push_str(&rare_word(rng.below(20_000)));
        } else {
            out.push_str(WORDS[rng.skewed(WORDS.len())]);
        }
    }
    out
}

/// The `n`-th rare word: pronounceable and unique.
#[must_use]
pub fn rare_word(mut n: usize) -> String {
    const C: &[u8] = b"bcdfglmnprstvz";
    const V: &[u8] = b"aeiou";
    let mut out = String::new();
    for _ in 0..4 {
        out.push(C[n % C.len()] as char);
        n /= C.len();
        out.push(V[n % V.len()] as char);
        n /= V.len();
    }
    out
}

fn sender(rng: &mut Rng, category: Category) -> Address {
    let n = rng.skewed(300);
    match category {
        Category::People => {
            let name = PEOPLE[n % PEOPLE.len()];
            Address {
                name: Some(name.into()),
                email: format!(
                    "{}{}@example.org",
                    name.to_lowercase().replace(' ', "."),
                    n / PEOPLE.len()
                ),
            }
        }
        _ => Address {
            name: Some(format!("Servizio {}", rare_word(n))),
            email: format!("noreply@{}.example.com", rare_word(n)),
        },
    }
}

fn record(rng: &mut Rng, n: usize, total: usize) -> MessageRecord {
    let category = match rng.below(10) {
        0..=3 => Category::People,
        4 | 5 => Category::Communications,
        6 | 7 => Category::Notifications,
        _ => Category::Newsletters,
    };
    // Three years of mail, evenly spread; about two messages per thread.
    let age = i64::try_from(total - n).unwrap_or(0) * (3 * 365 * 86_400_000 / 100_000);
    let received_at = NOW - age;
    let thread = if n > 50 && rng.below(2) == 0 {
        n - 1 - rng.below(50)
    } else {
        n
    };
    let mut labels = vec![if rng.below(10) < 8 { "INBOX" } else { "SENT" }.to_owned()];
    if rng.below(5) == 0 {
        labels.push(format!("Label_{}", rng.below(12)));
    }
    let attachments = if rng.below(6) == 0 {
        vec![AttachmentRecord {
            part_id: "2".into(),
            remote_id: None,
            filename: Some(format!("{}.pdf", sentence(rng, 2).replace(' ', "_"))),
            mime_type: "application/pdf".into(),
            size_bytes: Some(120_000),
            content_id: None,
            is_inline: false,
            kind: AttachmentKind::Pdf,
        }]
    } else {
        Vec::new()
    };
    let words = 3 + rng.below(6);
    MessageRecord {
        remote_id: format!("m{n}"),
        remote_thread_id: format!("t{thread}"),
        message_id_hdr: Some(format!("m{n}@synthetic")),
        in_reply_to: None,
        references: vec![],
        subject: sentence(rng, words),
        from: Some(sender(rng, category)),
        to: vec![Address {
            name: None,
            email: "me@example.org".into(),
        }],
        cc: vec![],
        bcc: vec![],
        reply_to: vec![],
        sent_at: Some(received_at),
        received_at,
        snippet: sentence(rng, 14),
        size_bytes: Some(4_000),
        is_read: rng.below(12) != 0,
        is_starred: rng.below(40) == 0,
        is_draft: false,
        has_calendar_invite: false,
        list_unsubscribe: None,
        one_click_unsubscribe: false,
        list_id: None,
        is_automated: category != Category::People,
        category,
        category_source: CategorySource::Heuristic,
        category_reason: None,
        labels,
        attachments,
    }
}

/// Fills an empty database with one account and `total` messages, bodies included. Returns
/// the id of the inbox.
pub async fn fill(store: &Store, total: usize) -> Result<i64, StoreError> {
    let account = store
        .write(|tx| {
            let id = mail::insert_account(
                tx,
                &NewAccount {
                    provider: "gmail".into(),
                    email: "me@example.org".into(),
                    display_name: "Sintetico".into(),
                    label: "Sintetico".into(),
                    color: "palette:blue".into(),
                },
            )?;
            let label = |remote_id: String, role: Option<&str>| LabelRecord {
                name: remote_id.clone(),
                remote_id,
                role: role.map(str::to_owned),
                color: None,
                hidden: false,
                total: 0,
                unread: 0,
            };
            let mut labels = vec![
                label("INBOX".into(), Some("inbox")),
                label("SENT".into(), Some("sent")),
                label("SPAM".into(), Some("spam")),
                label("TRASH".into(), Some("trash")),
            ];
            labels.extend((0..12).map(|n| label(format!("Label_{n}"), None)));
            mail::sync_labels(tx, id, &labels)?;
            Ok(id)
        })
        .await?;
    // Newest first, as the real sync does: row ids and dates run in opposite directions.
    let mut n = total;
    while n > 0 {
        let from = n.saturating_sub(2_000);
        store
            .write(move |tx| {
                let folders = mail::folder_ids(tx, account)?;
                let mut threads = BTreeSet::new();
                for i in (from..n).rev() {
                    let mut rng = Rng::new(0x9e37_79b9 ^ (i as u64).wrapping_mul(0x0100_0000_01b3));
                    let up =
                        mail::upsert_message(tx, account, &record(&mut rng, i, total), &folders)?;
                    let words = 40 + rng.below(120);
                    let text = sentence(&mut rng, words);
                    mail::save_body(
                        tx,
                        up.message,
                        &BodyRecord {
                            html_safe: Some(format!("<p>{text}</p>")),
                            text_plain: Some(text),
                            remote_images: vec![],
                            trackers_blocked: 0,
                            sanitizer_version: 1,
                        },
                    )?;
                    threads.insert(up.thread);
                }
                mail::refresh_threads(tx, &threads)
            })
            .await?;
        n = from;
    }
    store
        .read(move |c| Ok(mail::folder_ids(c, account)?["INBOX"]))
        .await
}
