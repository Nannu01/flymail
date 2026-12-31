//! Devices that talk through a folder of the user's mailbox.
#![allow(clippy::unwrap_used, reason = "test setup")]
#![allow(
    clippy::too_many_lines,
    reason = "each test tells one story end to end"
)]

#[allow(dead_code, reason = "shared with the tests of the mail")]
mod support;

use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex};

use flymail_core::server::{AuthMethod, Security, ServerConfig};
use flymail_mail::devices::relay::{Line, Reply};
use flymail_mail::devices::{
    self, DeviceError, Devices, FOLDER, HEADER, JOINING, Key, Peer, Shelf,
};
use flymail_mail::imap::sync::{ImapSync, Setup};
use flymail_mail::sync::SyncError;
use flymail_store::compose::{self, File, SignatureRow, TemplateRow};
use flymail_store::mail::{self as repo, NewAccount};
use flymail_store::{DbKey, Store, found, rusqlite, settings};
use serde_json::json;
use support::{PASSWORD, Server};

/// Last id given, and the messages.
type Messages = (u32, BTreeMap<String, Vec<u8>>);

/// A mailbox in memory.
#[derive(Default, Clone)]
struct Memory(Arc<Mutex<Messages>>);

impl Memory {
    fn len(&self) -> usize {
        self.0.lock().unwrap().1.len()
    }

    fn all(&self) -> Vec<String> {
        let inner = self.0.lock().unwrap();
        inner
            .1
            .values()
            .map(|m| String::from_utf8_lossy(m).into_owned())
            .collect()
    }

    fn edit(&self, f: impl Fn(&mut Vec<u8>)) {
        // As new messages: an id never changes meaning.
        let old = std::mem::take(&mut self.0.lock().unwrap().1);
        for (_, mut m) in old {
            f(&mut m);
            self.push(m);
        }
    }

    fn push(&self, m: Vec<u8>) {
        let mut inner = self.0.lock().unwrap();
        inner.0 += 1;
        let id = format!("{:04}", inner.0);
        inner.1.insert(id, m);
    }
}

impl Shelf for Memory {
    async fn list(&self) -> Result<Vec<String>, SyncError> {
        Ok(self.0.lock().unwrap().1.keys().cloned().collect())
    }

    async fn names(&self, ids: &[String]) -> Result<HashMap<String, String>, SyncError> {
        let inner = self.0.lock().unwrap();
        Ok(ids
            .iter()
            .filter_map(|id| {
                let text = String::from_utf8_lossy(&inner.1[id]).into_owned();
                let line = text.lines().find_map(|l| l.strip_prefix("X-Flymail: "))?;
                Some((id.clone(), line.to_owned()))
            })
            .collect())
    }

    async fn read(&self, id: &str) -> Result<Option<Vec<u8>>, SyncError> {
        Ok(self.0.lock().unwrap().1.get(id).cloned())
    }

    async fn add(&self, mime: &[u8]) -> Result<(), SyncError> {
        self.push(mime.to_vec());
        Ok(())
    }

    async fn remove(&self, ids: &[String]) -> Result<(), SyncError> {
        self.0.lock().unwrap().1.retain(|id, _| !ids.contains(id));
        Ok(())
    }
}

struct Device {
    _dir: tempfile::TempDir,
    store: Store,
    side: Devices,
}

async fn device(id: &str, key: &Key, joining: bool) -> Device {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(&dir.path().join("f.db"), &DbKey::from_bytes([1; 32])).unwrap();
    if joining {
        store
            .write(|tx| flymail_store::devices::set_state(tx, JOINING, Some("1")))
            .await
            .unwrap();
    }
    let side = Devices::new(
        store.clone(),
        key.clone(),
        Peer {
            id: id.into(),
            name: format!("Dispositivo {id}"),
            platform: "macos".into(),
            at: 0,
        },
        "io@example.it".into(),
        str::to_owned,
    );
    Device {
        _dir: dir,
        store,
        side,
    }
}

impl Device {
    async fn undo(&self, seconds: u8) {
        self.store
            .write(move |tx| {
                let mut s = settings::load(tx)?;
                s.compose.undo_seconds = seconds;
                settings::save(tx, s)
            })
            .await
            .unwrap();
    }

    async fn seconds(&self) -> u8 {
        self.store
            .read(settings::load)
            .await
            .unwrap()
            .compose
            .undo_seconds
    }

    async fn template(&self) {
        self.store
            .write(|tx| {
                compose::put_blob(tx, "k", b"contenuto del file")?;
                compose::save_template(
                    tx,
                    &TemplateRow {
                        id: 0,
                        name: "Segretissimo".into(),
                        subject: String::new(),
                        body_html: "<p>x</p>".into(),
                        attachments: vec![File {
                            key: "k".into(),
                            attachment_id: None,
                            filename: "a.txt".into(),
                            mime: "text/plain".into(),
                            size: 18,
                        }],
                        account_id: None,
                    },
                )
            })
            .await
            .unwrap();
    }
}

#[tokio::test]
async fn two_devices_agree_and_then_keep_quiet() {
    let (shelf, key) = (Memory::default(), Key::random(100));
    let mut a = device("a", &key, false).await;
    let mut b = device("b", &key, true).await;
    a.undo(30).await;
    b.undo(60).await;
    a.template().await;
    assert!(a.side.round(&shelf).await.unwrap().peers.is_empty());
    let round = b.side.round(&shelf).await.unwrap();
    assert!(round.applied.settings && round.applied.texts);
    assert_eq!(round.peers[0].name, "Dispositivo a");
    assert_eq!(b.seconds().await, 30);
    let t = b.store.read(compose::list_templates).await.unwrap();
    assert_eq!(t[0].attachments[0].filename, "a.txt");

    // Two states and one file, whatever the number of rounds.
    for _ in 0..3 {
        a.side.round(&shelf).await.unwrap();
        b.side.round(&shelf).await.unwrap();
    }
    assert_eq!(shelf.len(), 3);
    assert!(!a.side.note().await.unwrap());

    b.undo(45).await;
    assert!(b.side.note().await.unwrap());
    b.side.round(&shelf).await.unwrap();
    assert!(a.side.round(&shelf).await.unwrap().applied.settings);
    assert_eq!(a.seconds().await, 45);
    assert_eq!(shelf.len(), 3);

    // Someone empties the folder: everything comes back.
    shelf.0.lock().unwrap().1.clear();
    a.side.round(&shelf).await.unwrap();
    b.side.round(&shelf).await.unwrap();
    assert_eq!(shelf.len(), 3);
    assert_eq!((a.seconds().await, b.seconds().await), (45, 45));
}

#[tokio::test]
async fn who_reads_the_mailbox_learns_nothing_and_changes_nothing() {
    let (shelf, key) = (Memory::default(), Key::random(100));
    let mut a = device("a", &key, false).await;
    a.template().await;
    a.undo(30).await;
    a.side.round(&shelf).await.unwrap();
    for text in shelf.all() {
        for secret in ["Segretissimo", "undoSeconds", "contenuto", "Dispositivo"] {
            assert!(!text.contains(secret));
        }
        assert!(text.contains(HEADER));
        assert!(!text.contains(key.code().as_str()));
    }

    // Altered data are refused, and the good ones stay.
    let mut b = device("b", &key, true).await;
    b.side.round(&shelf).await.unwrap();
    a.undo(45).await;
    a.side.round(&shelf).await.unwrap();
    shelf.edit(|m| {
        let text = String::from_utf8(m.clone()).unwrap();
        let at = text.rfind("base64").unwrap() + 80;
        m[at] = if m[at] == b'A' { b'B' } else { b'A' };
    });
    b.side.round(&shelf).await.unwrap();
    assert_eq!(b.seconds().await, 30);
}

#[tokio::test]
async fn a_message_cannot_pass_itself_off_as_another() {
    let (shelf, key) = (Memory::default(), Key::random(100));
    let mut a = device("a", &key, false).await;
    a.side.round(&shelf).await.unwrap();
    shelf.edit(|m| {
        let text = String::from_utf8(m.clone()).unwrap();
        let line = text.lines().find(|l| l.starts_with(HEADER)).unwrap();
        *m = text
            .replace(line, &format!("{}z", &line[..line.len() - 1]))
            .into_bytes();
    });
    let mut b = device("b", &key, true).await;
    assert!(b.side.round(&shelf).await.unwrap().peers.is_empty());
}

#[tokio::test]
async fn a_new_code_leaves_the_old_devices_out() {
    let (shelf, old) = (Memory::default(), Key::random(100));
    let mut a = device("a", &old, false).await;
    let mut b = device("b", &old, true).await;
    a.side.round(&shelf).await.unwrap();
    b.side.round(&shelf).await.unwrap();
    assert!(devices::in_use(&shelf).await.unwrap());

    let new = Key::random(200);
    a.side = Devices::new(
        a.store.clone(),
        new.clone(),
        a.side.me.clone(),
        "io@example.it".into(),
        str::to_owned,
    );
    a.side.round(&shelf).await.unwrap();
    // Nothing sealed with the old code is left.
    assert_eq!(shelf.len(), 1);
    assert!(matches!(
        b.side.round(&shelf).await,
        Err(DeviceError::CodeChanged)
    ));
    assert_eq!(shelf.len(), 1);
    assert!(devices::find(&shelf, &old).await.unwrap().is_none());
    // The code alone is enough to come back.
    let typed = Key::from_code(&new.code()).unwrap();
    let found = devices::find(&shelf, &typed).await.unwrap().unwrap();
    assert_eq!(found.epoch(), 200);
}

#[tokio::test]
async fn a_dismissed_device_leaves_what_it_said() {
    let (shelf, key) = (Memory::default(), Key::random(100));
    let mut a = device("a", &key, false).await;
    let mut b = device("b", &key, true).await;
    b.undo(45).await;
    b.side.round(&shelf).await.unwrap();
    a.side.dismiss(&shelf, "b").await.unwrap();
    assert_eq!(shelf.len(), 1);
    let mut c = device("c", &key, true).await;
    c.side.round(&shelf).await.unwrap();
    assert_eq!(c.seconds().await, 45);
    c.side.leave(&shelf, false).await.unwrap();
    assert_eq!(shelf.len(), 1);
    a.side.leave(&shelf, true).await.unwrap();
    assert_eq!(shelf.len(), 0);
    assert_eq!(a.seconds().await, 45);
}

async fn imap(server: &Server, store: &Store) -> ImapSync {
    let account = store
        .write(|tx| {
            repo::insert_account(
                tx,
                &NewAccount {
                    provider: "imap".into(),
                    email: "io@example.it".into(),
                    display_name: "Io".into(),
                    label: "Prova".into(),
                    color: "palette:blue".into(),
                },
            )
        })
        .await
        .unwrap();
    let config = |port| ServerConfig {
        host: "127.0.0.1".into(),
        port,
        security: Security::Plain,
        username: "io@example.it".into(),
        auth: AuthMethod::Auto,
        legacy: None,
    };
    ImapSync::new(Setup {
        store: store.clone(),
        account,
        account_email: "io@example.it".into(),
        imap: config(server.imap_port),
        smtp: config(server.smtp_port),
        imap_password: PASSWORD.to_owned().into(),
        smtp_password: PASSWORD.to_owned().into(),
        events: Arc::new(|_| {}),
    })
}

#[tokio::test]
async fn through_a_real_folder_that_is_not_shown_as_mail() {
    for extensions in ["UIDPLUS MOVE CONDSTORE IDLE", ""] {
        let server = Server::start(extensions).await;
        let key = Key::random(100);
        let mut a = device("a", &key, false).await;
        let mut b = device("b", &key, true).await;
        let (on_a, on_b) = (imap(&server, &a.store).await, imap(&server, &b.store).await);
        assert!(devices::find(&on_a, &key).await.unwrap().is_none());
        a.template().await;
        a.store
            .write(|tx| {
                compose::save_signature(
                    tx,
                    &SignatureRow {
                        id: 0,
                        name: "Firma".into(),
                        body_html: "<p>Niccolò è qui</p>".into(),
                        above_quote: true,
                    },
                )
            })
            .await
            .unwrap();
        a.side.round(&on_a).await.unwrap();
        assert!(devices::find(&on_b, &key).await.unwrap().is_some());
        b.side.round(&on_b).await.unwrap();
        let signatures = b.store.read(compose::list_signatures).await.unwrap();
        assert_eq!(signatures[0].body_html, "<p>Niccolò è qui</p>");
        assert_eq!(
            b.store.read(compose::list_templates).await.unwrap().len(),
            1
        );
        for seconds in [20, 30, 45] {
            a.undo(seconds).await;
            a.side.round(&on_a).await.unwrap();
            b.side.round(&on_b).await.unwrap();
            assert_eq!(b.seconds().await, seconds);
        }
        assert_eq!(server.edit(|s| s.folder(FOLDER).messages.len()), 3);

        // The mail does not know about it.
        on_b.run_once().await.unwrap();
        let folders = b.store.read(repo::list_folders).await.unwrap();
        assert!(!folders.iter().any(|f| f.name == FOLDER));
        let messages = b
            .store
            .read(move |c| repo::count_messages(c, 1))
            .await
            .unwrap();
        assert_eq!(messages, 0);
    }
}

// ---------------------------------------------------------------------------------------------
// What the AI found

impl Device {
    /// An account with one message, the same on every device.
    async fn mail(&self, header: &'static str, at: i64) -> i64 {
        self.store
            .write(move |tx| {
                let account = match repo::find_account(tx, "gmail", "io@example.it")? {
                    Some(id) => id,
                    None => repo::insert_account(
                        tx,
                        &NewAccount {
                            provider: "gmail".into(),
                            email: "io@example.it".into(),
                            display_name: "Io".into(),
                            label: "Personale".into(),
                            color: "palette:blue".into(),
                        },
                    )?,
                };
                let thread = {
                    tx.execute(
                        "INSERT INTO threads (account_id, remote_thread_id, subject, last_message_at)
                         VALUES (?1, ?2, 'x', ?3)",
                        rusqlite::params![account, header, at],
                    )?;
                    tx.last_insert_rowid()
                };
                tx.execute(
                    "INSERT INTO messages (account_id, thread_id, message_id_hdr, received_at)
                     VALUES (?1, ?2, ?3, ?4)",
                    rusqlite::params![account, thread, header, at],
                )?;
                let message = tx.last_insert_rowid();
                tx.execute(
                    "INSERT OR IGNORE INTO folders (account_id, remote_id, name, role, kind)
                     VALUES (?1, 'INBOX', 'INBOX', 'inbox', 'label')",
                    [account],
                )?;
                tx.execute(
                    "INSERT INTO message_folders (message_id, folder_id)
                     SELECT ?1, id FROM folders WHERE account_id = ?2",
                    [message, account],
                )?;
                Ok(message)
            })
            .await
            .unwrap()
    }

    async fn found(&self, message: i64, kind: &'static str, state: &'static str, sure: bool) {
        self.store
            .write(move |tx| {
                let card = json!({ "what": { "kind": kind }, "state": state, "event": 7 });
                found::save_events(tx, message, &[card], sure)
            })
            .await
            .unwrap();
    }

    /// Kind and state of the only card of a message.
    async fn card(&self, message: i64) -> Option<(String, String)> {
        let all = self
            .store
            .read(move |c| found::events::<serde_json::Value>(c, message))
            .await
            .unwrap()?;
        let one = |v: &serde_json::Value| v.as_str().unwrap_or_default().to_owned();
        Some(
            all.first()
                .map(|f| (one(&f["what"]["kind"]), one(&f["state"])))
                .unwrap_or_default(),
        )
    }
}

#[allow(clippy::unnecessary_wraps)] // as `card` answers
fn is(kind: &str, state: &str) -> Option<(String, String)> {
    Some((kind.into(), state.into()))
}

#[tokio::test]
async fn old_cards_leave_together_when_the_reading_ends() {
    let (shelf, key) = (Memory::default(), Key::random(100));
    let mut a = device("a", &key, false).await;
    let long_ago = repo::now_ms() - 400 * 24 * 3_600_000;
    let mut old = Vec::new();
    for id in ["<1@x>", "<2@x>", "<3@x>"] {
        old.push(a.mail(id, long_ago).await);
    }
    a.found(old[0], "parcel", "proposed", false).await;
    a.side.round(&shelf).await.unwrap();
    // One more is not worth a message of its own, while there is still something to read.
    a.found(old[1], "bill", "proposed", false).await;
    assert!(!a.side.note().await.unwrap());
    a.found(old[2], "train", "proposed", false).await;
    assert!(a.side.note().await.unwrap());
    a.side.round(&shelf).await.unwrap();
    assert!(!a.side.note().await.unwrap());
}

#[tokio::test]
async fn cards_are_the_same_everywhere() {
    let (shelf, key) = (Memory::default(), Key::random(100));
    let mut a = device("a", &key, false).await;
    let mut b = device("b", &key, true).await;
    let now = repo::now_ms();
    let (a1, a2) = (a.mail("<1@x>", now).await, a.mail("<2@x>", now).await);
    let b1 = b.mail("<1@x>", now).await;
    a.found(a1, "parcel", "added", false).await;
    a.found(a2, "bill", "proposed", false).await;
    a.side.round(&shelf).await.unwrap();
    let round = b.side.round(&shelf).await.unwrap();
    assert!(round.applied.found);
    // The event is in the calendar of who added it: here it is looked for again.
    assert_eq!(b.card(b1).await, is("parcel", "proposed"));
    // This message was not here yet.
    let b2 = b.mail("<2@x>", now).await;
    assert_eq!(b.card(b2).await, None);
    assert_eq!(b.store.write(found::absorb).await.unwrap(), 1);
    assert_eq!(b.card(b2).await, is("bill", "proposed"));
    assert!(!b.side.note().await.unwrap());

    // The user says it is something else: it is told at once, and nothing undoes it.
    b.found(b1, "payment", "done", true).await;
    assert!(b.side.note().await.unwrap());
    b.side.round(&shelf).await.unwrap();
    tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    a.found(a1, "parcel", "proposed", false).await;
    a.side.round(&shelf).await.unwrap();
    assert_eq!(a.card(a1).await, is("payment", "done"));
    b.side.round(&shelf).await.unwrap();
    assert_eq!(b.card(b1).await, is("payment", "done"));

    // Then there is nothing more to say.
    let quiet = shelf.len();
    a.side.round(&shelf).await.unwrap();
    b.side.round(&shelf).await.unwrap();
    assert_eq!(shelf.len(), quiet);
    // Someone empties the folder: a new device finds the cards all the same.
    shelf.0.lock().unwrap().1.clear();
    a.side.round(&shelf).await.unwrap();
    b.side.round(&shelf).await.unwrap();
    let mut c = device("c", &key, true).await;
    let c2 = c.mail("<2@x>", now).await;
    c.side.round(&shelf).await.unwrap();
    assert_eq!(c.card(c2).await, is("bill", "proposed"));
    for text in shelf.all() {
        assert!(!text.contains("payment") && !text.contains("<1@x>"));
    }
}

#[tokio::test]
async fn cards_outlive_who_found_them() {
    let (shelf, key) = (Memory::default(), Key::random(100));
    let mut a = device("a", &key, false).await;
    let mut b = device("b", &key, true).await;
    let old = 1000;
    let (a1, b1) = (a.mail("<1@x>", old).await, b.mail("<1@x>", old).await);
    a.found(a1, "train", "proposed", false).await;
    a.side.round(&shelf).await.unwrap();
    b.side.round(&shelf).await.unwrap();
    assert_eq!(b.card(b1).await, is("train", "proposed"));
    // The one who found it is gone: the others answer for it.
    b.side.dismiss(&shelf, "a").await.unwrap();
    let mut c = device("c", &key, true).await;
    let c1 = c.mail("<1@x>", old).await;
    c.side.round(&shelf).await.unwrap();
    assert_eq!(c.card(c1).await, is("train", "proposed"));
    // Another code: what was told before cannot be read, and it is told again.
    let key = Key::random(200);
    let mut b = Device {
        side: Devices::new(
            b.store.clone(),
            key.clone(),
            Peer {
                id: "b".into(),
                name: "B".into(),
                platform: "macos".into(),
                at: 0,
            },
            "io@example.it".into(),
            str::to_owned,
        ),
        ..b
    };
    b.side.round(&shelf).await.unwrap();
    let mut d = device("d", &key, true).await;
    let d1 = d.mail("<1@x>", old).await;
    d.side.round(&shelf).await.unwrap();
    assert_eq!(d.card(d1).await, is("train", "proposed"));
}

#[tokio::test]
async fn many_small_pages_become_few() {
    let (shelf, key) = (Memory::default(), Key::random(100));
    let mut a = device("a", &key, false).await;
    let mut b = device("b", &key, true).await;
    let now = repo::now_ms();
    let a1 = a.mail("<1@x>", now).await;
    for _ in 0..40 {
        a.found(a1, "bill", "proposed", true).await;
        a.side.round(&shelf).await.unwrap();
    }
    assert!(shelf.len() < 35, "{} messages", shelf.len());
    a.found(a1, "payment", "proposed", true).await;
    a.side.round(&shelf).await.unwrap();
    let b1 = b.mail("<1@x>", now).await;
    b.side.round(&shelf).await.unwrap();
    assert_eq!(b.card(b1).await, is("payment", "proposed"));
}

#[tokio::test]
async fn a_phone_asks_and_a_computer_answers() {
    let (shelf, key) = (Memory::default(), Key::random(100));
    let line = |key: &Key| Line::new(key.clone(), "io@example.it".into());
    let (mut phone, mut mac, mut other) = (line(&key), line(&key), line(&key));
    let id = phone.ask(&shelf, "mac", b"che ore sono?").await.unwrap();
    assert_eq!(phone.check(&shelf, &id).await.unwrap(), Reply::Waiting);
    assert!(!shelf.all().concat().contains("che ore"));
    // It is for one computer only, and for who has the code.
    assert_eq!(other.listen(&shelf, "altro").await.unwrap(), vec![]);
    let mut stranger = line(&Key::random(100));
    assert_eq!(stranger.listen(&shelf, "mac").await.unwrap(), vec![]);
    let kept = shelf.all();
    let asked = mac.listen(&shelf, "mac").await.unwrap();
    assert_eq!(asked.len(), 1);
    assert_eq!(asked[0].body, b"che ore sono?");
    assert_eq!(phone.check(&shelf, &id).await.unwrap(), Reply::Taken);
    // Put back by who can write in the folder: it was answered already.
    shelf.push(kept[0].clone().into_bytes());
    assert_eq!(mac.listen(&shelf, "mac").await.unwrap(), vec![]);
    mac.answer(&shelf, &asked[0].id, b"le tre").await.unwrap();
    let answer = phone.check(&shelf, &id).await.unwrap();
    assert_eq!(answer, Reply::Answer(b"le tre".to_vec()));
    assert_eq!(shelf.len(), 0);
    // Nobody came: the phone takes it back.
    let id = phone.ask(&shelf, "mac", b"ci sei?").await.unwrap();
    phone.check(&shelf, &id).await.unwrap();
    phone.withdraw(&shelf, &id).await.unwrap();
    assert_eq!(shelf.len(), 0);
}
