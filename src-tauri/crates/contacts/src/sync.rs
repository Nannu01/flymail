//! Keeps the address books of an account equal to the server's, and sends it the user's
//! changes. Same rules as the calendars (`flymail_calendar::sync`).

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use flymail_auth::api::ApiError;
use flymail_auth::google::Endpoints;
use flymail_calendar::sync::{can_write, version_of};
use flymail_calendar::{PimError, Round};
use flymail_core::pim::ContactFields;
use flymail_net::dav::{CALENDARSERVER, CARDDAV, DAV, Dav, DavError};
use flymail_store::contacts::{self, BookRow, ContactRecord, Photo};
use flymail_store::pim::{self, Change, Op};
use flymail_store::{Store, StoreError, mail};
use futures_util::StreamExt as _;
use tokio::sync::OnceCell;
use url::Url;

use crate::avatar;
use crate::people::{Item, People};
use crate::vcard::{self, Picture};

const VCARD: &str = "text/vcard; charset=utf-8";
const RACES: usize = 3;
/// Google has one address book, without a name.
const PEOPLE: &str = "people";
/// Pictures downloaded in a round, and at the same time.
const PHOTOS: u32 = 200;
const PARALLEL: usize = 6;
const MAX_PHOTO: usize = 5 * 1024 * 1024;

#[derive(Debug, Clone)]
pub enum Source {
    Google(People),
    Dav(DavBooks),
}

#[derive(Debug, Clone)]
pub struct DavBooks {
    dav: Dav,
    start: Url,
    home: Arc<OnceCell<Url>>,
}

impl DavBooks {
    #[must_use]
    pub fn new(dav: Dav, start: Url) -> Self {
        Self {
            dav,
            start,
            home: Arc::default(),
        }
    }

    async fn home(&self) -> Result<&Url, DavError> {
        self.home
            .get_or_try_init(|| self.dav.home(&self.start, CARDDAV))
            .await
    }
}

#[derive(Debug, Clone)]
pub struct ContactSync {
    pub store: Store,
    pub account: i64,
    pub email: String,
    pub source: Source,
}

impl ContactSync {
    pub async fn run(&self) -> Result<Round, PimError> {
        let mut round = self.drain().await?;
        round.changed |= match &self.source {
            Source::Google(p) => self.pull_google(p).await?,
            Source::Dav(d) => self.pull_dav(d).await?,
        };
        round.changed |= self.get_photos().await?;
        Ok(round)
    }

    async fn books(&self) -> Result<Vec<BookRow>, StoreError> {
        let account = self.account;
        let mut all = self.store.read(contacts::books).await?;
        all.retain(|b| b.account_id == account);
        Ok(all)
    }

    // -- Google

    async fn pull_google(&self, p: &People) -> Result<bool, PimError> {
        let account = self.account;
        self.store
            .write(move |tx| {
                contacts::save_books(tx, account, &[(PEOPLE.into(), "Google".into(), false)])
            })
            .await?;
        let Some(book) = self.books().await?.into_iter().next() else {
            return Ok(false);
        };
        let changed = self.pull_people(p, &book).await?;
        if let Err(e) = self.pull_others(p).await {
            // Only suggestions: the contacts are there.
            tracing::debug!(account, error = %e, "other contacts not read");
        }
        Ok(changed)
    }

    async fn pull_people(&self, p: &People, book: &BookRow) -> Result<bool, PimError> {
        let mut token = book.sync_token.clone();
        let mut page = None;
        let mut seen = HashSet::new();
        let (mut skipped, mut changed) = (false, false);
        let id = book.id;
        loop {
            let answer = match p.changes(token.as_deref(), page.as_deref()).await {
                Err(ApiError::Expired) if token.is_some() => {
                    (token, page) = (None, None);
                    continue;
                }
                other => other?,
            };
            let last = answer.next_page.is_none();
            changed |= !answer.items.is_empty();
            for item in &answer.items {
                if let Item::Contact { record, .. } = item {
                    seen.insert(record.remote_id.clone());
                }
            }
            let gone_after = (token.is_none() && last).then(|| seen.clone());
            let items = answer.items;
            skipped |= self
                .store
                .write(move |tx| {
                    let mut any = false;
                    for item in &items {
                        any |= !save_person(tx, id, item)?;
                    }
                    if let Some(seen) = gone_after {
                        let waiting = pim::waiting(tx, "contact", id)?;
                        for old in contacts::contact_etags(tx, id)?.into_keys() {
                            if !seen.contains(&old) && !waiting.contains(&old) {
                                contacts::delete_contact(tx, id, &old)?;
                            }
                        }
                    }
                    Ok(any)
                })
                .await?;
            page = answer.next_page;
            if page.is_some() {
                continue;
            }
            if !skipped {
                let token = answer.sync_token;
                self.store
                    .write(move |tx| contacts::set_book_sync(tx, id, token.as_deref(), None))
                    .await?;
            }
            return Ok(changed);
        }
    }

    async fn pull_others(&self, p: &People) -> Result<(), PimError> {
        let account = self.account;
        let mut token = self
            .store
            .read(move |c| mail::sync_state_get(c, account, PEOPLE, "other_token"))
            .await?
            .filter(|t| !t.is_empty());
        let mut page = None;
        loop {
            let answer = match p.others(token.as_deref(), page.as_deref()).await {
                Err(ApiError::Expired) if token.is_some() => {
                    (token, page) = (None, None);
                    continue;
                }
                other => other?,
            };
            page = answer.next_page;
            let next = answer.sync_token.filter(|_| page.is_none());
            self.store
                .write(move |tx| {
                    contacts::note_other_addresses(tx, &answer.items)?;
                    if let Some(t) = next {
                        mail::sync_state_set(tx, account, PEOPLE, "other_token", &t)?;
                    }
                    Ok(())
                })
                .await?;
            if page.is_none() {
                return Ok(());
            }
        }
    }

    // -- CardDAV

    async fn pull_dav(&self, d: &DavBooks) -> Result<bool, PimError> {
        let home = d.home().await?;
        let props = "<d:displayname/><d:resourcetype/><d:current-user-privilege-set/>\
                     <s:getctag/><d:sync-token/>";
        let entries = d.dav.propfind(home, "1", props).await?;
        let found: Vec<_> = entries
            .iter()
            .filter(|e| {
                e.prop(DAV, "resourcetype")
                    .is_some_and(|t| t.contains(CARDDAV, "addressbook"))
            })
            .collect();
        let versions: HashMap<String, Option<String>> = found
            .iter()
            .map(|e| (e.href.to_string(), version_of(e)))
            .collect();
        let listed: Vec<(String, String, bool)> = found
            .iter()
            .map(|e| {
                let name = e.text(DAV, "displayname");
                (
                    e.href.to_string(),
                    name.unwrap_or_else(|| "Contatti".into()),
                    !can_write(e),
                )
            })
            .collect();
        let account = self.account;
        let mut changed = self
            .store
            .write(move |tx| contacts::save_books(tx, account, &listed))
            .await?;
        for b in self.books().await? {
            let version = versions.get(&b.remote_id).cloned().flatten();
            if version.is_some() && version == b.ctag {
                continue;
            }
            changed |= self.pull_book(d, &b, version).await?;
        }
        Ok(changed)
    }

    async fn pull_book(
        &self,
        d: &DavBooks,
        b: &BookRow,
        version: Option<String>,
    ) -> Result<bool, PimError> {
        let url = Url::parse(&b.remote_id).map_err(|_| PimError::Gone)?;
        let book = b.id;
        let known = self
            .store
            .read(move |c| contacts::contact_etags(c, book))
            .await?;
        let changes = d.dav.changes(&url, b.sync_token.as_deref(), &known).await?;
        let any = !changes.changed.is_empty() || !changes.deleted.is_empty();
        let mut skipped = false;
        for batch in changes.changed.chunks(200) {
            let files = d.dav.multiget(&url, CARDDAV, batch).await?;
            let mut cards = Vec::with_capacity(files.len());
            for (href, etag, text) in files {
                let record = read_card(&href, etag, text).await;
                cards.push((href, record));
            }
            skipped |= self
                .store
                .write(move |tx| {
                    let waiting = pim::waiting(tx, "contact", book)?;
                    let mut any = false;
                    for (href, record) in &cards {
                        if waiting.contains(href) {
                            any = true;
                        } else if let Some(r) = record {
                            contacts::put_contact(tx, book, r)?;
                        } else {
                            contacts::delete_contact(tx, book, href)?;
                        }
                    }
                    Ok(any)
                })
                .await?;
        }
        let (deleted, token) = (changes.deleted, changes.sync_token);
        self.store
            .write(move |tx| {
                let waiting = pim::waiting(tx, "contact", book)?;
                for href in deleted.iter().filter(|h| !waiting.contains(h)) {
                    contacts::delete_contact(tx, book, href)?;
                }
                if skipped {
                    return Ok(());
                }
                contacts::set_book_sync(tx, book, token.as_deref(), version.as_deref())
            })
            .await?;
        Ok(any)
    }

    // -- Pictures

    async fn get_photos(&self) -> Result<bool, PimError> {
        let account = self.account;
        let todo = self
            .store
            .read(move |c| contacts::photos_to_get(c, account, PHOTOS))
            .await?;
        let mut got = false;
        let mut answers = futures_util::stream::iter(todo)
            .map(|(id, url)| async move {
                let image = self.photo(&url).await;
                (id, url, image)
            })
            .buffer_unordered(PARALLEL);
        while let Some((id, url, image)) = answers.next().await {
            let webp = match image {
                Ok(webp) => webp.unwrap_or_default(),
                // Another time.
                Err(e) if e.is_transient() => continue,
                Err(_) => Vec::new(),
            };
            got |= !webp.is_empty();
            self.store
                .write(move |tx| contacts::set_photo(tx, id, &url, &webp))
                .await?;
        }
        Ok(got)
    }

    async fn photo(&self, url: &str) -> Result<Option<Vec<u8>>, PimError> {
        let url = Url::parse(url).map_err(|_| PimError::Gone)?;
        let bytes = match &self.source {
            Source::Google(_) => public_picture(&url).await?,
            Source::Dav(d) => d.dav.download(&d.start, &url).await?,
        };
        if bytes.len() > MAX_PHOTO {
            return Ok(None);
        }
        Ok(avatar::photo(bytes).await)
    }

    /// The picture the user has at the provider, if it is not the one already known. `Ok(None)`
    /// when nothing changed.
    pub async fn own_photo(
        &self,
        known: Option<String>,
    ) -> Result<Option<Option<(String, Vec<u8>)>>, PimError> {
        match &self.source {
            Source::Google(p) => {
                let url = p.api().profile_picture(&Endpoints::default()).await?;
                if url == known {
                    return Ok(None);
                }
                let Some(url) = url else {
                    return Ok(Some(None));
                };
                let image = self.photo(&url).await?;
                Ok(Some(image.map(|i| (url, i))))
            }
            Source::Dav(d) => {
                let me = self.my_card(d).await?;
                let email = self.email.clone();
                let image = self
                    .store
                    .read(move |c| {
                        for k in contacts::contacts(c)? {
                            if me.as_ref() == Some(&k.remote_id) && k.has_photo {
                                return contacts::photo(c, k.id);
                            }
                        }
                        contacts::photo_of(c, &email)
                    })
                    .await?;
                Ok(Some(image.map(|i| ("contact".to_owned(), i))))
            }
        }
    }

    /// The contact that is the user themself, as Apple's address book says.
    async fn my_card(&self, d: &DavBooks) -> Result<Option<String>, PimError> {
        let entries = d.dav.propfind(d.home().await?, "1", "<s:me-card/>").await?;
        Ok(entries
            .iter()
            .find_map(|e| e.href_of(CALENDARSERVER, "me-card"))
            .map(|u| u.to_string()))
    }

    // -- Changes

    async fn drain(&self) -> Result<Round, PimError> {
        let mut round = Round::default();
        let account = self.account;
        while let Some(op) = self
            .store
            .read(move |c| pim::next_op(c, account, "contact"))
            .await?
        {
            round.changed = true;
            let result = match &self.source {
                Source::Google(p) => self.send_google(p, &op).await,
                Source::Dav(d) => self.send_dav(d, &op).await,
            };
            match result {
                Ok(()) => {}
                Err(e) if e.is_transient() || e.blocks_account() => return Err(e),
                Err(e) => {
                    tracing::warn!(account, error = %e, "contact change refused");
                    round.refused.push(e.to_string());
                    self.undo(&op).await?;
                }
            }
        }
        Ok(round)
    }

    async fn send_google(&self, p: &People, op: &Op) -> Result<(), PimError> {
        let saved = match &op.change {
            Change::CreateContact { fields, tried } => {
                if *tried && self.arrived(p, op).await? {
                    return Ok(());
                }
                let (id, again) = (
                    op.id,
                    Change::CreateContact {
                        fields: fields.clone(),
                        tried: true,
                    },
                );
                self.store
                    .write(move |tx| pim::rewrite_op(tx, id, &again))
                    .await?;
                p.create(&op.target, fields).await?
            }
            Change::UpdateContact { old, new } => p.update(&op.target, old, new).await?,
            Change::DeleteContact => {
                p.delete(&op.target).await?;
                None
            }
            _ => None,
        };
        let op = op.clone();
        self.store
            .write(move |tx| {
                pim::finish_op(tx, op.id)?;
                if let Some(item) = &saved {
                    save_person(tx, op.container, item)?;
                }
                Ok(())
            })
            .await?;
        Ok(())
    }

    /// Looks whether a contact whose creation got no answer is there after all.
    async fn arrived(&self, p: &People, op: &Op) -> Result<bool, PimError> {
        let books = self.books().await?;
        let Some(book) = books.iter().find(|b| b.id == op.container) else {
            return Ok(false);
        };
        self.pull_people(p, book).await?;
        let (account, id) = (self.account, op.id);
        let next = self
            .store
            .read(move |c| pim::next_op(c, account, "contact"))
            .await?;
        // `save_person` recognizes the mark and takes the operation away.
        Ok(next.is_none_or(|o| o.id != id))
    }

    async fn send_dav(&self, d: &DavBooks, op: &Op) -> Result<(), PimError> {
        let url = Url::parse(&op.target).map_err(|_| PimError::Gone)?;
        let written = match &op.change {
            Change::CreateContact { fields, .. } => {
                let uid = url
                    .path_segments()
                    .and_then(|mut s| s.next_back())
                    .map(|n| n.trim_end_matches(".vcf").to_owned())
                    .unwrap_or_default();
                let text = vcard::create(fields, &uid).to_string();
                match d.dav.put(&url, VCARD, text.clone(), None).await {
                    Ok(etag) => Some((text, etag)),
                    Err(DavError::Changed) => Some(d.dav.get(&url).await?),
                    Err(e) => return Err(e.into()),
                }
            }
            Change::UpdateContact { old, new } => Some(rewrite(d, &url, old, new).await?),
            Change::DeleteContact => {
                d.dav.delete(&url).await?;
                None
            }
            _ => None,
        };
        let written = match written {
            Some((_, None)) => Some(d.dav.get(&url).await?),
            other => other,
        };
        let record = match written {
            Some((text, etag)) => read_card(&op.target, etag, text).await,
            None => None,
        };
        let op = op.clone();
        self.store
            .write(move |tx| {
                pim::finish_op(tx, op.id)?;
                if let Some(r) = &record
                    && !pim::waiting(tx, "contact", op.container)?.contains(&op.target)
                {
                    contacts::put_contact(tx, op.container, r)?;
                }
                Ok(())
            })
            .await?;
        Ok(())
    }

    /// Gives up on a contact and takes back the server's version of it.
    async fn undo(&self, op: &Op) -> Result<(), PimError> {
        let new = matches!(op.change, Change::CreateContact { .. });
        let record = match &self.source {
            _ if new => None,
            Source::Google(p) => match p.get(&op.target).await? {
                Some(Item::Contact { record, .. }) => Some(*record),
                _ => None,
            },
            Source::Dav(d) => {
                let url = Url::parse(&op.target).map_err(|_| PimError::Gone)?;
                match d.dav.get(&url).await {
                    Ok((text, etag)) => read_card(&op.target, etag, text).await,
                    Err(DavError::NotFound) => None,
                    Err(e) => return Err(e.into()),
                }
            }
        };
        let op = op.clone();
        self.store
            .write(move |tx| {
                pim::drop_ops(tx, "contact", op.container, &op.target)?;
                match &record {
                    Some(r) => contacts::put_contact(tx, op.container, r).map(|_| ()),
                    None => contacts::delete_contact(tx, op.container, &op.target).map(|_| ()),
                }
            })
            .await?;
        Ok(())
    }
}

type Tx<'a> = flymail_store::rusqlite::Transaction<'a>;

/// Saves a contact read from Google; false if there are changes to it still to send.
fn save_person(tx: &Tx<'_>, book: i64, item: &Item) -> Result<bool, StoreError> {
    let waiting = pim::waiting(tx, "contact", book)?;
    match item {
        Item::Gone(id) => {
            if waiting.contains(id) {
                return Ok(false);
            }
            contacts::delete_contact(tx, book, id)?;
        }
        Item::Contact { record, mark } => {
            if let Some(mark) = mark
                && *mark != record.remote_id
                && contacts::contact_etags(tx, book)?.contains_key(mark)
            {
                // Made here: it arrived, whatever we knew about it.
                tx.execute(
                    "DELETE FROM pim_ops WHERE kind = 'contact' AND container = ?1 AND target = ?2
                       AND json_extract(payload, '$.op') = 'create_contact'",
                    flymail_store::rusqlite::params![book, mark],
                )?;
                contacts::rename_contact(tx, book, mark, &record.remote_id)?;
                if pim::waiting(tx, "contact", book)?.contains(&record.remote_id) {
                    return Ok(false);
                }
            } else if waiting.contains(&record.remote_id) {
                return Ok(false);
            }
            contacts::put_contact(tx, book, record)?;
        }
    }
    Ok(true)
}

async fn rewrite(
    d: &DavBooks,
    url: &Url,
    old: &ContactFields,
    new: &ContactFields,
) -> Result<(String, Option<String>), PimError> {
    for _ in 0..RACES {
        let (text, etag) = d.dav.get(url).await?;
        let mut card = vcard::open(&text).ok_or(PimError::Gone)?;
        vcard::apply(&mut card, old, new);
        let text = card.to_string();
        match d
            .dav
            .put(
                url,
                VCARD,
                text.clone(),
                Some(etag.as_deref().unwrap_or("*")),
            )
            .await
        {
            Ok(etag) => return Ok((text, etag)),
            Err(DavError::Changed) => {}
            Err(e) => return Err(e.into()),
        }
    }
    Err(DavError::Refused(503).into())
}

/// A contact from its file; `None` for lists and unreadable files.
async fn read_card(href: &str, etag: Option<String>, text: String) -> Option<ContactRecord> {
    let card = vcard::open(&text).filter(|c| !vcard::is_group(c))?;
    let photo = match vcard::picture(&card) {
        Some(Picture::Bytes(b)) => avatar::photo(b).await.map_or(Photo::None, Photo::Image),
        Some(Picture::Url(u)) => Photo::Url(u),
        None => Photo::None,
    };
    Some(ContactRecord {
        remote_id: href.to_owned(),
        etag,
        fields: vcard::read(&card),
        raw: Some(text),
        photo,
    })
}

async fn public_picture(url: &Url) -> Result<Vec<u8>, PimError> {
    if url.scheme() != "https" {
        return Err(PimError::Gone);
    }
    let network = |e: reqwest::Error| ApiError::Network(e.without_url().to_string());
    let answer = flymail_net::http_client()
        .get(url.clone())
        .send()
        .await
        .map_err(network)?;
    if !answer.status().is_success() {
        return Err(PimError::Gone);
    }
    Ok(answer.bytes().await.map_err(network)?.to_vec())
}
