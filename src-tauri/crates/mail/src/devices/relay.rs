//! A phone asks, a computer of the same user answers: the questions for the AI travel sealed
//! through the folder the devices already share (`docs/ARCHITECTURE.md` §4.9). It is slower than
//! a direct connection by a few seconds, and works from everywhere without a server or an open
//! port.

use std::collections::{HashMap, HashSet};

use flymail_store::mail::now_ms;

use super::{Key, Kind, Name, STALE, Shelf, key_id, unwrap, wrap};
use crate::sync::SyncError;

/// A question for this computer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    pub id: String,
    pub body: Vec<u8>,
}

/// What became of a question.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reply {
    /// Nobody took it yet.
    Waiting,
    /// The computer is thinking.
    Taken,
    Answer(Vec<u8>),
}

/// One end of the line.
#[derive(Debug)]
pub struct Line {
    key: Key,
    email: String,
    /// What is in the folder, by id: a message never changes.
    known: HashMap<String, Option<Name>>,
    /// Questions already answered: who writes in the folder could put an old one back.
    seen: HashSet<String>,
}

impl Line {
    #[must_use]
    pub fn new(key: Key, account_email: String) -> Self {
        Self {
            key,
            email: account_email,
            known: HashMap::new(),
            seen: HashSet::new(),
        }
    }

    async fn look(&mut self, folder: &impl Shelf) -> Result<(), SyncError> {
        let ids: HashSet<String> = folder.list().await?.into_iter().collect();
        self.known.retain(|id, _| ids.contains(id));
        let new: Vec<String> = ids
            .into_iter()
            .filter(|id| !self.known.contains_key(id))
            .collect();
        if !new.is_empty() {
            let names = folder.names(&new).await?;
            for id in new {
                let name = names.get(&id).and_then(|n| Name::parse(n));
                self.known.insert(id, name);
            }
        }
        Ok(())
    }

    /// The messages of a kind, sealed with this key.
    fn all(&self, kind: Kind) -> Vec<(String, Name)> {
        let mine = key_id(&self.key);
        self.known
            .iter()
            .filter_map(|(id, n)| Some((id.clone(), n.clone()?)))
            .filter(|(_, n)| n.kind == kind && n.key == mine)
            .collect()
    }

    async fn put(
        &self,
        folder: &impl Shelf,
        kind: Kind,
        id: String,
        body: &[u8],
    ) -> Result<(), SyncError> {
        let name = Name {
            kind,
            epoch: self.key.epoch(),
            key: key_id(&self.key),
            id,
        };
        let sealed = self.key.seal(&name.to_string(), body);
        folder.add(&wrap(&self.email, &name, &sealed)?).await
    }

    async fn open(
        &self,
        folder: &impl Shelf,
        id: &str,
        name: &Name,
    ) -> Result<Option<Vec<u8>>, SyncError> {
        let name = name.to_string();
        Ok(folder
            .read(id)
            .await?
            .and_then(|mime| unwrap(&mime))
            .filter(|(written, _)| *written == name)
            .and_then(|(_, sealed)| self.key.open(&name, &sealed)))
    }

    // -----------------------------------------------------------------------------------------
    // The phone

    /// Leaves a question for the device `to`. Returns its name.
    pub async fn ask(
        &mut self,
        folder: &impl Shelf,
        to: &str,
        body: &[u8],
    ) -> Result<String, SyncError> {
        let id = format!("{}.{}", now_ms(), &crate::compose::random_id()[..16]);
        self.put(folder, Kind::Ask, format!("{to}.{id}"), body)
            .await?;
        Ok(id)
    }

    /// Looks for the answer; when it is there, it takes it away.
    pub async fn check(&mut self, folder: &impl Shelf, id: &str) -> Result<Reply, SyncError> {
        self.look(folder).await?;
        if let Some((at, name)) = self.all(Kind::Answer).into_iter().find(|(_, n)| n.id == id) {
            let body = self.open(folder, &at, &name).await?;
            folder.remove(&[at]).await?;
            return body
                .map(Reply::Answer)
                .ok_or_else(|| SyncError::Other("the answer cannot be read".into()));
        }
        Ok(if self.asked(id).is_some() {
            Reply::Waiting
        } else {
            Reply::Taken
        })
    }

    fn asked(&self, id: &str) -> Option<String> {
        self.all(Kind::Ask)
            .into_iter()
            .find(|(_, n)| n.id.split_once('.').is_some_and(|(_, rest)| rest == id))
            .map(|(at, _)| at)
    }

    /// Takes back a question nobody took.
    pub async fn withdraw(&mut self, folder: &impl Shelf, id: &str) -> Result<(), SyncError> {
        match self.asked(id) {
            Some(at) => folder.remove(&[at]).await,
            None => Ok(()),
        }
    }

    // -----------------------------------------------------------------------------------------
    // The computer

    /// The new questions for the device `me`. They are taken away: who asked knows that somebody
    /// is thinking.
    pub async fn listen(
        &mut self,
        folder: &impl Shelf,
        me: &str,
    ) -> Result<Vec<Request>, SyncError> {
        self.look(folder).await?;
        let mut out = Vec::new();
        let mut done = Vec::new();
        for (at, name) in self.all(Kind::Ask) {
            let Some((to, id)) = name.id.split_once('.') else {
                continue;
            };
            if to != me {
                continue;
            }
            // Who asked has given up by now, or it was put back.
            let old = name.at().is_none_or(|t| (now_ms() - t).abs() > STALE);
            if !old
                && self.seen.insert(id.to_owned())
                && let Some(body) = self.open(folder, &at, &name).await?
            {
                out.push(Request {
                    id: id.to_owned(),
                    body,
                });
            }
            done.push(at);
        }
        if !done.is_empty() {
            folder.remove(&done).await?;
        }
        Ok(out)
    }

    pub async fn answer(
        &self,
        folder: &impl Shelf,
        id: &str,
        body: &[u8],
    ) -> Result<(), SyncError> {
        self.put(folder, Kind::Answer, id.to_owned(), body).await
    }
}
