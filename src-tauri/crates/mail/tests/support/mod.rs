//! A small IMAP and SMTP server in memory, with the extensions to switch on and off.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::sync::{Arc, Mutex};

use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::Notify;

pub const PASSWORD: &str = "segreta \"già\"";

#[derive(Clone, Debug)]
pub struct Msg {
    pub uid: u32,
    pub flags: Vec<String>,
    pub raw: Vec<u8>,
    pub modseq: u64,
    /// Order of arrival in the mailbox: moving a message does not change its date.
    pub at: u64,
}

#[derive(Default, Debug)]
pub struct Folder {
    pub attributes: String,
    pub validity: u32,
    pub next: u32,
    pub messages: Vec<Msg>,
}

#[derive(Default, Debug)]
pub struct State {
    pub folders: BTreeMap<String, Folder>,
    pub capabilities: String,
    pub modseq: u64,
    /// `(sender, recipients, message)`.
    pub delivered: Vec<(String, Vec<String>, String)>,
    /// Closes the SMTP connection instead of confirming.
    pub drop_after_data: bool,
    /// Refuses moves to this folder.
    pub refuse: Option<String>,
    pub commands: Vec<String>,
}

impl State {
    pub fn folder(&mut self, name: &str) -> &mut Folder {
        self.folders.get_mut(name).unwrap()
    }

    pub fn add_folder(&mut self, name: &str, attributes: &str) {
        self.folders.insert(
            name.into(),
            Folder {
                attributes: attributes.into(),
                validity: 1,
                next: 1,
                messages: Vec::new(),
            },
        );
    }

    pub fn put(&mut self, folder: &str, flags: &[&str], raw: &str) -> u32 {
        self.modseq += 1;
        let modseq = self.modseq;
        let f = self.folder(folder);
        let uid = f.next;
        f.next += 1;
        f.messages.push(Msg {
            uid,
            flags: flags.iter().map(|&s| s.to_owned()).collect(),
            raw: raw.as_bytes().to_vec(),
            modseq,
            at: modseq,
        });
        uid
    }

    pub fn subjects(&self, folder: &str) -> Vec<String> {
        self.folders[folder]
            .messages
            .iter()
            .map(|m| {
                String::from_utf8_lossy(&m.raw)
                    .lines()
                    .find_map(|l| l.strip_prefix("Subject: ").map(str::to_owned))
                    .unwrap_or_default()
            })
            .collect()
    }
}

#[derive(Clone)]
pub struct Server {
    pub state: Arc<Mutex<State>>,
    pub changed: Arc<Notify>,
    pub imap_port: u16,
    pub smtp_port: u16,
}

pub fn mail(id: &str, from: &str, subject: &str, extra: &str) -> String {
    format!(
        "Message-ID: <{id}>\r\nDate: Thu, 24 Dec 2026 10:00:00 +0100\r\nFrom: {from}\r\n\
         To: io@example.it\r\nSubject: {subject}\r\n{extra}\
         Content-Type: text/plain; charset=utf-8\r\n\r\nTesto di {subject}.\r\n"
    )
}

impl Server {
    pub async fn start(capabilities: &str) -> Self {
        let mut state = State {
            capabilities: capabilities.into(),
            ..State::default()
        };
        state.add_folder("INBOX", "");
        let imap = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let smtp = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let server = Self {
            state: Arc::new(Mutex::new(state)),
            changed: Arc::default(),
            imap_port: imap.local_addr().unwrap().port(),
            smtp_port: smtp.local_addr().unwrap().port(),
        };
        let s = server.clone();
        tokio::spawn(async move {
            while let Ok((tcp, _)) = imap.accept().await {
                let s = s.clone();
                tokio::spawn(async move { s.imap(tcp).await });
            }
        });
        let s = server.clone();
        tokio::spawn(async move {
            while let Ok((tcp, _)) = smtp.accept().await {
                let s = s.clone();
                tokio::spawn(async move { s.smtp(tcp).await });
            }
        });
        server
    }

    pub fn edit<T>(&self, f: impl FnOnce(&mut State) -> T) -> T {
        let out = f(&mut self.state.lock().unwrap());
        self.changed.notify_waiters();
        out
    }

    async fn imap(&self, tcp: TcpStream) -> Option<()> {
        let mut io = BufReader::new(tcp);
        io.write_all(b"* OK pronto\r\n").await.ok()?;
        let mut selected = String::new();
        loop {
            let mut line = String::new();
            if io.read_line(&mut line).await.ok()? == 0 {
                return None;
            }
            let line = line.trim_end().to_owned();
            let (tag, rest) = line.split_once(' ')?;
            let (tag, rest) = (tag.to_owned(), rest.to_owned());
            let mut literal = Vec::new();
            if let Some(n) = rest
                .rsplit_once('{')
                .and_then(|(_, n)| n.trim_end_matches('}').parse::<usize>().ok())
            {
                io.write_all(b"+ avanti\r\n").await.ok()?;
                literal = vec![0; n];
                io.read_exact(&mut literal).await.ok()?;
                let mut end = String::new();
                io.read_line(&mut end).await.ok()?;
            }
            if rest == "IDLE" {
                let changed = self.changed.notified();
                io.write_all(b"+ idling\r\n").await.ok()?;
                let mut done = String::new();
                tokio::select! {
                    () = changed => {
                        let n = self.state.lock().unwrap().folder(&selected).messages.len();
                        io.write_all(format!("* {n} EXISTS\r\n").as_bytes()).await.ok()?;
                        io.read_line(&mut done).await.ok()?;
                    }
                    _ = io.read_line(&mut done) => {}
                }
                io.write_all(format!("{tag} OK fine\r\n").as_bytes())
                    .await
                    .ok()?;
                continue;
            }
            let answer = self.answer(&tag, &rest, &literal, &mut selected);
            io.write_all(&answer).await.ok()?;
            if rest == "LOGOUT" {
                return None;
            }
        }
    }

    fn answer(&self, tag: &str, line: &str, literal: &[u8], selected: &mut String) -> Vec<u8> {
        let mut guard = self.state.lock().unwrap();
        let s = &mut *guard;
        if !line.starts_with("AUTHENTICATE") {
            s.commands.push(line.to_owned());
        }
        let upper = line.to_uppercase();
        let names: Vec<String> = line
            .split('"')
            .skip(1)
            .step_by(2)
            .map(str::to_owned)
            .collect();
        let ok = |text: &str| format!("{text}{tag} OK fatto\r\n").into_bytes();
        let condstore = s.capabilities.contains("CONDSTORE");
        if upper.starts_with("CAPABILITY") {
            return ok(&format!(
                "* CAPABILITY IMAP4rev1 AUTH=PLAIN SASL-IR {}\r\n",
                s.capabilities
            ));
        }
        if let Some(secret) = line.strip_prefix("AUTHENTICATE PLAIN ") {
            use base64::Engine as _;
            let raw = base64::engine::general_purpose::STANDARD
                .decode(secret)
                .unwrap();
            return if raw == format!("\0io@example.it\0{PASSWORD}").as_bytes() {
                ok("")
            } else {
                format!("{tag} NO [AUTHENTICATIONFAILED] no\r\n").into_bytes()
            };
        }
        if upper.starts_with("LIST") {
            let list: String = s.folders.iter().fold(String::new(), |mut out, (n, f)| {
                write!(out, "* LIST ({}) \"/\" \"{n}\"\r\n", f.attributes).unwrap();
                out
            });
            return ok(&list);
        }
        if upper.starts_with("CREATE") {
            s.add_folder(&names[0], "");
            return ok("");
        }
        if upper.starts_with("STATUS") {
            let modseq = s.modseq;
            let f = s.folder(&names[0]);
            let unseen = f
                .messages
                .iter()
                .filter(|m| !m.flags.iter().any(|x| x == "\\Seen"))
                .count();
            let extra = if condstore {
                format!(" HIGHESTMODSEQ {modseq}")
            } else {
                String::new()
            };
            return ok(&format!(
                "* STATUS \"{}\" (MESSAGES {} UNSEEN {unseen} UIDNEXT {} UIDVALIDITY {}{extra})\r\n",
                names[0],
                f.messages.len(),
                f.next,
                f.validity
            ));
        }
        if upper.starts_with("EXAMINE") || upper.starts_with("SELECT") {
            selected.clone_from(&names[0]);
            let modseq = s.modseq;
            let f = s.folder(&names[0]);
            let extra = if condstore {
                format!("* OK [HIGHESTMODSEQ {modseq}] x\r\n")
            } else {
                String::new()
            };
            return ok(&format!(
                "* {} EXISTS\r\n* OK [UIDVALIDITY {}] x\r\n* OK [UIDNEXT {}] x\r\n{extra}",
                f.messages.len(),
                f.validity,
                f.next
            ));
        }
        if upper.starts_with("APPEND") {
            let flags = line.split(['(', ')']).nth(1).unwrap_or_default();
            let flags: Vec<&str> = flags.split_whitespace().collect();
            let uid = s.put(&names[0], &flags, &String::from_utf8_lossy(literal));
            return if s.capabilities.contains("UIDPLUS") {
                format!("{tag} OK [APPENDUID 1 {uid}] fatto\r\n").into_bytes()
            } else {
                ok("")
            };
        }
        if let Some(rest) = upper.strip_prefix("UID SEARCH ") {
            let f = s.folder(selected);
            let found: Vec<String> = f
                .messages
                .iter()
                .filter(|m| {
                    if let Some(set) = rest.strip_prefix("UID ") {
                        in_set(set, m.uid, f.next - 1)
                    } else if rest.starts_with("HEADER") {
                        String::from_utf8_lossy(&m.raw).contains(&names[0])
                    } else if rest == "DELETED" {
                        m.flags.iter().any(|x| x == "\\Deleted")
                    } else {
                        true
                    }
                })
                .map(|m| m.uid.to_string())
                .collect();
            return ok(&format!("* SEARCH {}\r\n", found.join(" ")));
        }
        if let Some(rest) = line.strip_prefix("UID FETCH ") {
            let (set, items) = rest.split_once(' ').unwrap();
            let since: u64 = items
                .split_once("CHANGEDSINCE ")
                .map_or(0, |(_, n)| n.trim_end_matches(')').parse().unwrap());
            let f = s.folder(selected);
            let mut out = Vec::new();
            for (i, m) in f.messages.iter().enumerate() {
                if in_set(set, m.uid, f.next - 1) && m.modseq > since {
                    out.extend(fetch(i + 1, m, items));
                }
            }
            out.extend(ok(""));
            return out;
        }
        if let Some(rest) = line.strip_prefix("UID STORE ") {
            s.modseq += 1;
            let modseq = s.modseq;
            let set = rest.split(' ').next().unwrap().to_owned();
            let add = rest.contains(" +FLAGS");
            let flags: Vec<String> = rest
                .split(['(', ')'])
                .nth(1)
                .unwrap()
                .split(' ')
                .map(str::to_owned)
                .collect();
            let f = s.folder(selected);
            let last = f.next - 1;
            for m in f.messages.iter_mut().filter(|m| in_set(&set, m.uid, last)) {
                m.modseq = modseq;
                m.flags.retain(|x| !flags.contains(x));
                if add {
                    m.flags.extend(flags.clone());
                }
            }
            return ok("");
        }
        if upper.starts_with("UID MOVE ") || upper.starts_with("UID COPY ") {
            if s.refuse.as_ref() == Some(&names[0]) {
                return format!("{tag} NO [OVERQUOTA] spazio finito\r\n").into_bytes();
            }
            let set = line.split(' ').nth(2).unwrap().to_owned();
            let last = s.folder(selected).next - 1;
            let picked: Vec<Msg> = s
                .folder(selected)
                .messages
                .iter()
                .filter(|m| in_set(&set, m.uid, last))
                .cloned()
                .collect();
            if upper.starts_with("UID MOVE") {
                s.folder(selected)
                    .messages
                    .retain(|m| !in_set(&set, m.uid, last));
            }
            let (mut from, mut to) = (Vec::new(), Vec::new());
            for m in picked {
                let flags: Vec<&str> = m.flags.iter().map(String::as_str).collect();
                from.push(m.uid.to_string());
                let uid = s.put(&names[0], &flags, &String::from_utf8_lossy(&m.raw));
                s.folder(&names[0]).messages.last_mut().unwrap().at = m.at;
                to.push(uid.to_string());
            }
            return if s.capabilities.contains("UIDPLUS") {
                ok(&format!(
                    "* OK [COPYUID 1 {} {}] spostati\r\n",
                    from.join(","),
                    to.join(",")
                ))
            } else {
                ok("")
            };
        }
        if upper.contains("EXPUNGE") {
            let set = upper.strip_prefix("UID EXPUNGE ").map(str::to_owned);
            let f = s.folder(selected);
            let last = f.next - 1;
            f.messages.retain(|m| {
                !m.flags.iter().any(|x| x == "\\Deleted")
                    || set.as_ref().is_some_and(|set| !in_set(set, m.uid, last))
            });
            return ok("");
        }
        ok("")
    }

    async fn smtp(&self, tcp: TcpStream) -> Option<()> {
        let mut io = BufReader::new(tcp);
        io.write_all(b"220 pronto\r\n").await.ok()?;
        let (mut from, mut to) = (String::new(), Vec::new());
        loop {
            let mut line = String::new();
            if io.read_line(&mut line).await.ok()? == 0 {
                return None;
            }
            let line = line.trim_end().to_owned();
            let address = || line.split(['<', '>']).nth(1).unwrap_or_default().to_owned();
            let reply = if line.starts_with("EHLO") {
                "250-prova\r\n250-SIZE 1000000\r\n250 AUTH LOGIN PLAIN"
            } else if line.starts_with("AUTH PLAIN") {
                "235 ok"
            } else if line.starts_with("MAIL FROM") {
                from = address();
                "250 ok"
            } else if line.starts_with("RCPT TO") {
                to.push(address());
                if address().starts_with("inesistente") {
                    "550 5.1.1 utente sconosciuto"
                } else {
                    "250 ok"
                }
            } else if line == "DATA" {
                io.write_all(b"354 avanti\r\n").await.ok()?;
                let mut data = String::new();
                loop {
                    let mut l = String::new();
                    io.read_line(&mut l).await.ok()?;
                    if l == ".\r\n" {
                        break;
                    }
                    data.push_str(l.strip_prefix('.').unwrap_or(&l));
                }
                let mut s = self.state.lock().unwrap();
                s.delivered
                    .push((from.clone(), std::mem::take(&mut to), data));
                if s.drop_after_data {
                    return None;
                }
                "250 accettato"
            } else if line == "QUIT" {
                "221 ciao"
            } else {
                "500 ?"
            };
            io.write_all(format!("{reply}\r\n").as_bytes()).await.ok()?;
        }
    }
}

fn in_set(set: &str, uid: u32, last: u32) -> bool {
    set.split(',').any(|part| {
        let (a, b) = part.split_once(':').unwrap_or((part, part));
        let value = |x: &str| if x == "*" { last } else { x.parse().unwrap() };
        let (a, b) = (value(a), value(b));
        (a.min(b)..=a.max(b)).contains(&uid)
    })
}

fn fetch(n: usize, m: &Msg, items: &str) -> Vec<u8> {
    let text = String::from_utf8_lossy(&m.raw).into_owned();
    let (head, body) = text.split_once("\r\n\r\n").unwrap();
    let mut out = format!("* {n} FETCH (UID {} FLAGS ({})", m.uid, m.flags.join(" "));
    if items.contains("INTERNALDATE") {
        write!(
            out,
            " INTERNALDATE \"24-Dec-2026 10:{:02}:00 +0100\" RFC822.SIZE {}",
            m.at % 60,
            m.raw.len()
        )
        .unwrap();
    }
    if items.contains("BODYSTRUCTURE") {
        write!(
            out,
            " BODYSTRUCTURE (\"TEXT\" \"PLAIN\" (\"CHARSET\" \"utf-8\") NIL NIL \"8BIT\" {} 1)",
            body.len()
        )
        .unwrap();
    }
    if items.contains("HEADER.FIELDS") {
        let head = format!("{head}\r\n\r\n");
        write!(out, " BODY[HEADER.FIELDS (X)] {{{}}}\r\n{head}", head.len()).unwrap();
    }
    if items.contains("BODY.PEEK[1]") {
        let origin = if items.contains("<0.") { "<0>" } else { "" };
        write!(out, " BODY[1]{origin} {{{}}}\r\n{body}", body.len()).unwrap();
    }
    if items.contains("BODY.PEEK[]") {
        write!(out, " BODY[] {{{}}}\r\n{text}", text.len()).unwrap();
    }
    out.push_str(")\r\n");
    out.into_bytes()
}
