//! Keeps the calendars of an account equal to the server's, and sends it the user's changes.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use flymail_auth::api::ApiError;
use flymail_core::mail::Address;
use flymail_core::pim::EventRecord;
use flymail_net::dav::{APPLE, CALDAV, CALENDARSERVER, DAV, Dav, DavError, Entry};
use flymail_store::pim::{self, CalendarRecord, CalendarRow, Change, Op};
use flymail_store::{Store, StoreError};
use tokio::sync::OnceCell;
use url::Url;

use crate::google::{self, GoogleCalendar, Item};
use crate::ics;

/// Attempts to change an object that keeps changing on the server.
const RACES: usize = 3;
const ICS: &str = "text/calendar; charset=utf-8";

/// Why calendars or contacts could not be synchronized.
#[derive(Debug, thiserror::Error)]
pub enum PimError {
    #[error(transparent)]
    Google(#[from] ApiError),
    #[error(transparent)]
    Dav(#[from] DavError),
    #[error(transparent)]
    Store(#[from] StoreError),
    /// The object to change is not there, or cannot be understood.
    #[error("the object is no longer on the server")]
    Gone,
}

impl PimError {
    /// Worth trying again later as it is.
    #[must_use]
    pub fn is_transient(&self) -> bool {
        match self {
            Self::Google(e) => e.is_transient(),
            Self::Dav(e) => e.is_transient(),
            Self::Store(_) => true,
            Self::Gone => false,
        }
    }

    /// About the account and not about one change: the queue waits for the user to fix it.
    #[must_use]
    pub fn blocks_account(&self) -> bool {
        matches!(
            self,
            Self::Google(ApiError::Auth(_) | ApiError::Disabled | ApiError::MissingScope)
                | Self::Dav(DavError::Auth | DavError::Unsafe)
        )
    }
}

/// What a round did.
#[derive(Debug, Default)]
pub struct Round {
    pub changed: bool,
    /// Changes the server did not accept, undone here.
    pub refused: Vec<String>,
}

#[derive(Debug, Clone)]
pub enum Source {
    Google(GoogleCalendar),
    Dav(DavCalendars),
}

#[derive(Debug, Clone)]
pub struct DavCalendars {
    dav: Dav,
    start: Url,
    /// Where the user's calendars are, and if the server invites the guests.
    home: Arc<OnceCell<(Url, bool)>>,
}

impl DavCalendars {
    #[must_use]
    pub fn new(dav: Dav, start: Url) -> Self {
        Self {
            dav,
            start,
            home: Arc::default(),
        }
    }

    async fn home(&self) -> Result<&(Url, bool), DavError> {
        self.home
            .get_or_try_init(|| async {
                let home = self.dav.home(&self.start, CALDAV).await?;
                let schedules = self.dav.schedules(&home).await;
                Ok((home, schedules))
            })
            .await
    }

    async fn calendars(&self) -> Result<Vec<(CalendarRecord, Option<String>)>, DavError> {
        let (home, schedules) = self.home().await?;
        let props = "<d:displayname/><d:resourcetype/><d:current-user-privilege-set/>\
             <a:calendar-color/><c:supported-calendar-component-set/><s:getctag/><d:sync-token/>";
        let entries = self.dav.propfind(home, "1", props).await?;
        let mut out: Vec<(CalendarRecord, Option<String>)> = entries
            .iter()
            .filter(|e| holds_events(e))
            .map(|e| (calendar_of(e, *schedules), version_of(e)))
            .collect();
        // The main one is not marked: the first that can be written.
        if let Some(c) = out.iter_mut().find(|c| !c.0.read_only) {
            c.0.primary = true;
        }
        Ok(out)
    }
}

/// Anything that changes when the collection does.
#[must_use]
pub fn version_of(e: &Entry) -> Option<String> {
    e.text(CALENDARSERVER, "getctag")
        .or_else(|| e.text(DAV, "sync-token"))
}

fn holds_events(e: &Entry) -> bool {
    e.prop(DAV, "resourcetype")
        .is_some_and(|t| t.contains(CALDAV, "calendar"))
        && e.prop(CALDAV, "supported-calendar-component-set")
            .is_none_or(|s| {
                s.children.is_empty()
                    || s.children.iter().any(|c| {
                        c.attributes
                            .iter()
                            .any(|(n, v)| n == "name" && v.eq_ignore_ascii_case("VEVENT"))
                    })
            })
}

/// True if the user may write in a collection (or the server does not say).
#[must_use]
pub fn can_write(e: &Entry) -> bool {
    e.prop(DAV, "current-user-privilege-set").is_none_or(|p| {
        p.children.is_empty()
            || ["write", "write-content", "all"]
                .iter()
                .any(|n| p.contains(DAV, n))
    })
}

fn calendar_of(e: &Entry, schedules: bool) -> CalendarRecord {
    CalendarRecord {
        remote_id: e.href.to_string(),
        name: e
            .text(DAV, "displayname")
            .unwrap_or_else(|| "Calendario".into()),
        // "#FF2968FF": without the transparency.
        color: e
            .text(APPLE, "calendar-color")
            .and_then(|c| c.get(..7).map(str::to_owned))
            .filter(|c| c.starts_with('#')),
        time_zone: None,
        primary: false,
        read_only: !can_write(e),
        visible: true,
        schedules,
    }
}

#[derive(Debug, Clone)]
pub struct CalendarSync {
    pub store: Store,
    pub account: i64,
    pub me: Address,
    pub source: Source,
}

impl CalendarSync {
    /// Sends the changes in the queue, then reads what is new.
    pub async fn run(&self) -> Result<Round, PimError> {
        let mut round = self.drain().await?;
        round.changed |= match &self.source {
            Source::Google(g) => self.pull_google(g).await?,
            Source::Dav(d) => self.pull_dav(d).await?,
        };
        Ok(round)
    }

    async fn calendars(&self) -> Result<Vec<CalendarRow>, StoreError> {
        let account = self.account;
        let mut all = self.store.read(pim::calendars).await?;
        all.retain(|c| c.account_id == account);
        Ok(all)
    }

    // -- Google

    async fn pull_google(&self, g: &GoogleCalendar) -> Result<bool, PimError> {
        let listed = g.calendars().await?;
        let account = self.account;
        let mut changed = self
            .store
            .write(move |tx| pim::save_calendars(tx, account, &listed))
            .await?;
        for c in self.calendars().await? {
            match self.pull_google_calendar(g, &c).await {
                Ok(any) => changed |= any,
                // A calendar someone stopped sharing does not stop the others.
                Err(PimError::Google(ApiError::NotFound | ApiError::Refused { .. })) => {
                    tracing::debug!(account, calendar = c.id, "calendar not readable");
                }
                Err(e) => return Err(e),
            }
        }
        Ok(changed)
    }

    async fn pull_google_calendar(
        &self,
        g: &GoogleCalendar,
        c: &CalendarRow,
    ) -> Result<bool, PimError> {
        let mut token = c.sync_token.clone();
        let mut page = None;
        let mut seen = HashSet::new();
        let mut skipped = false;
        let mut changed = false;
        loop {
            let answer = match g
                .changes(&c.remote_id, token.as_deref(), page.as_deref())
                .await
            {
                Err(ApiError::Expired) if token.is_some() => {
                    (token, page) = (None, None);
                    continue;
                }
                other => other?,
            };
            let full = token.is_none();
            let last = answer.next_page.is_none();
            if full {
                seen.extend(answer.items.iter().map(|i| match i {
                    Item::Event(e) => e.remote_id.clone(),
                    Item::Gone(id) => id.clone(),
                }));
            }
            changed |= !answer.items.is_empty();
            let calendar = c.id;
            let keep: Vec<String> = if full && last {
                seen.iter().cloned().collect()
            } else {
                Vec::new()
            };
            let next_token = answer.sync_token;
            let items = answer.items;
            let some_skipped = self
                .store
                .write(move |tx| {
                    let waiting = pim::waiting(tx, "event", calendar)?;
                    let mut any = false;
                    for item in &items {
                        any |= !save_google(tx, calendar, item, &waiting)?;
                    }
                    if full && last {
                        let keep: Vec<String> = keep.into_iter().chain(waiting).collect();
                        pim::forget_events(tx, calendar, &keep)?;
                    }
                    Ok(any)
                })
                .await?;
            skipped |= some_skipped;
            page = answer.next_page;
            if page.is_some() {
                continue;
            }
            // Something was left out because of changes still to send: ask for it again.
            if !skipped {
                self.store
                    .write(move |tx| {
                        pim::set_calendar_sync(tx, calendar, next_token.as_deref(), None)
                    })
                    .await?;
            }
            return Ok(changed);
        }
    }

    // -- CalDAV

    async fn pull_dav(&self, d: &DavCalendars) -> Result<bool, PimError> {
        let listed = d.calendars().await?;
        let versions: HashMap<String, Option<String>> = listed
            .iter()
            .map(|(c, v)| (c.remote_id.clone(), v.clone()))
            .collect();
        let records: Vec<CalendarRecord> = listed.into_iter().map(|(c, _)| c).collect();
        let account = self.account;
        let mut changed = self
            .store
            .write(move |tx| pim::save_calendars(tx, account, &records))
            .await?;
        for c in self.calendars().await? {
            let version = versions.get(&c.remote_id).cloned().flatten();
            if version.is_some() && version == c.ctag {
                continue;
            }
            changed |= self.pull_dav_calendar(d, &c, version).await?;
        }
        Ok(changed)
    }

    async fn pull_dav_calendar(
        &self,
        d: &DavCalendars,
        c: &CalendarRow,
        version: Option<String>,
    ) -> Result<bool, PimError> {
        let url = Url::parse(&c.remote_id).map_err(|_| PimError::Gone)?;
        let calendar = c.id;
        let known = self
            .store
            .read(move |conn| pim::event_etags(conn, calendar))
            .await?;
        let changes = d.dav.changes(&url, c.sync_token.as_deref(), &known).await?;
        let any = !changes.changed.is_empty() || !changes.deleted.is_empty();
        let mut skipped = false;
        for batch in changes.changed.chunks(200) {
            let files = d.dav.multiget(&url, CALDAV, batch).await?;
            let me = self.me.email.clone();
            skipped |= self
                .store
                .write(move |tx| {
                    let waiting = pim::waiting(tx, "event", calendar)?;
                    let mut any = false;
                    for (href, etag, text) in &files {
                        if waiting.contains(href) {
                            any = true;
                            continue;
                        }
                        save_file(tx, calendar, href, etag.as_deref(), text, &me)?;
                    }
                    Ok(any)
                })
                .await?;
        }
        let deleted = changes.deleted;
        let token = changes.sync_token;
        self.store
            .write(move |tx| {
                let waiting = pim::waiting(tx, "event", calendar)?;
                for href in deleted.iter().filter(|h| !waiting.contains(h)) {
                    pim::delete_event(tx, calendar, href)?;
                }
                if skipped {
                    return Ok(());
                }
                pim::set_calendar_sync(tx, calendar, token.as_deref(), version.as_deref())
            })
            .await?;
        Ok(any)
    }

    // -- Changes

    /// Sends the queue in order. A change the server refuses is undone; without network, or if
    /// the account does not work, the queue waits.
    async fn drain(&self) -> Result<Round, PimError> {
        let mut round = Round::default();
        let account = self.account;
        while let Some(op) = self
            .store
            .read(move |c| pim::next_op(c, account, "event"))
            .await?
        {
            let calendar = op.container;
            let Some(row) = self.store.read(move |c| pim::calendar(c, calendar)).await? else {
                self.store
                    .write(move |tx| pim::finish_op(tx, op.id))
                    .await?;
                continue;
            };
            round.changed = true;
            match self.send(&row, &op).await {
                Ok(()) => {}
                Err(e) if e.is_transient() || e.blocks_account() => return Err(e),
                Err(e) => {
                    tracing::warn!(account, error = %e, "event change refused");
                    round.refused.push(e.to_string());
                    self.undo(&row, &op).await?;
                }
            }
        }
        Ok(round)
    }

    async fn send(&self, c: &CalendarRow, op: &Op) -> Result<(), PimError> {
        match &self.source {
            Source::Google(g) => self.send_google(g, c, op).await,
            Source::Dav(d) => self.send_dav(d, c, op).await,
        }
    }

    async fn send_google(
        &self,
        g: &GoogleCalendar,
        c: &CalendarRow,
        op: &Op,
    ) -> Result<(), PimError> {
        let id = |at: Option<i64>| self.google_id(c.id, &op.target, at);
        let saved = match &op.change {
            Change::CreateEvent { fields, .. } => {
                Some(g.create(&c.remote_id, &op.target, fields).await?)
            }
            Change::UpdateEvent { at, patch } => {
                Some(g.update(&c.remote_id, &id(*at).await?, patch).await?)
            }
            Change::DeleteEvent { at } => {
                g.delete(&c.remote_id, &id(*at).await?).await?;
                None
            }
            Change::Respond { at, answer } => Some(
                g.respond(&c.remote_id, &id(*at).await?, &self.me.email, *answer)
                    .await?,
            ),
            _ => None,
        };
        let item = saved.as_ref().and_then(google::read);
        let (calendar, op) = (c.id, op.clone());
        self.store
            .write(move |tx| {
                pim::finish_op(tx, op.id)?;
                if let Some(item) = &item {
                    let waiting = pim::waiting(tx, "event", calendar)?;
                    save_google(tx, calendar, item, &waiting)?;
                }
                Ok(())
            })
            .await?;
        Ok(())
    }

    /// The id of an event, or of one occurrence of it.
    async fn google_id(
        &self,
        calendar: i64,
        series: &str,
        at: Option<i64>,
    ) -> Result<String, PimError> {
        let Some(at) = at else {
            return Ok(series.to_owned());
        };
        let name = series.to_owned();
        let (own, master) = self
            .store
            .read(move |c| {
                Ok((
                    pim::event_at(c, calendar, &name, Some(at))?,
                    pim::event_at(c, calendar, &name, None)?,
                ))
            })
            .await?;
        Ok(own.map_or_else(
            || {
                let all_day = master.is_some_and(|m| m.record.fields.when.all_day);
                google::instance_id(series, at, all_day)
            },
            |e| e.record.remote_id,
        ))
    }

    async fn send_dav(&self, d: &DavCalendars, c: &CalendarRow, op: &Op) -> Result<(), PimError> {
        let url = Url::parse(&op.target).map_err(|_| PimError::Gone)?;
        let written = match &op.change {
            Change::CreateEvent { fields, uid } => {
                let text = ics::create(fields, uid, &self.me).to_string();
                match d.dav.put(&url, ICS, text.clone(), None).await {
                    Ok(etag) => Some((text, etag)),
                    // It had arrived the first time.
                    Err(DavError::Changed) => Some(d.dav.get(&url).await?),
                    Err(e) => return Err(e.into()),
                }
            }
            Change::DeleteEvent { at: None } => {
                d.dav.delete(&url).await?;
                None
            }
            change => self.rewrite(d, &url, change).await?,
        };
        let written = match written {
            // The server may have changed the file, or not say its version.
            Some((_, None)) => Some(d.dav.get(&url).await?),
            other => other,
        };
        let (calendar, op, me) = (c.id, op.clone(), self.me.email.clone());
        self.store
            .write(move |tx| {
                pim::finish_op(tx, op.id)?;
                if let Some((text, etag)) = &written
                    && !pim::waiting(tx, "event", calendar)?.contains(&op.target)
                {
                    save_file(tx, calendar, &op.target, etag.as_deref(), text, &me)?;
                }
                Ok(())
            })
            .await?;
        Ok(())
    }

    /// Reads the file, changes it and writes it back, again if someone else was faster. `None`
    /// if nothing is left of the event.
    async fn rewrite(
        &self,
        d: &DavCalendars,
        url: &Url,
        change: &Change,
    ) -> Result<Option<(String, Option<String>)>, PimError> {
        for _ in 0..RACES {
            let (text, etag) = d.dav.get(url).await?;
            let mut file = ics::open(&text).ok_or(PimError::Gone)?;
            let done = match change {
                Change::UpdateEvent { at, patch } => ics::update(&mut file, *at, patch, &self.me),
                Change::DeleteEvent { at: Some(at) } => {
                    if !ics::cancel(&mut file, *at) {
                        d.dav.delete(url).await?;
                        return Ok(None);
                    }
                    true
                }
                Change::Respond { at, answer } => {
                    ics::respond(&mut file, *at, &self.me.email, *answer)
                }
                _ => false,
            };
            if !done {
                return Err(PimError::Gone);
            }
            let text = file.to_string();
            match d
                .dav
                .put(url, ICS, text.clone(), Some(etag.as_deref().unwrap_or("*")))
                .await
            {
                Ok(etag) => return Ok(Some((text, etag))),
                Err(DavError::Changed) => {}
                Err(e) => return Err(e.into()),
            }
        }
        Err(DavError::Refused(503).into())
    }

    /// Gives up on an object and takes back the server's version of it.
    async fn undo(&self, c: &CalendarRow, op: &Op) -> Result<(), PimError> {
        let found = match &self.source {
            Source::Google(g) => match g.event(&c.remote_id, &op.target).await {
                Ok(v) => google::read(&v).map(Found::Google),
                Err(ApiError::NotFound) => None,
                Err(e) => return Err(e.into()),
            },
            Source::Dav(d) => {
                let url = Url::parse(&op.target).map_err(|_| PimError::Gone)?;
                match d.dav.get(&url).await {
                    Ok((text, etag)) => Some(Found::File(text, etag)),
                    Err(DavError::NotFound) => None,
                    Err(e) => return Err(e.into()),
                }
            }
        };
        let (calendar, target, me) = (c.id, op.target.clone(), self.me.email.clone());
        self.store
            .write(move |tx| {
                pim::drop_ops(tx, "event", calendar, &target)?;
                match &found {
                    // The occurrences too: everything is read again.
                    Some(Found::Google(item)) => {
                        pim::delete_event(tx, calendar, &target)?;
                        save_google(tx, calendar, item, &[])?;
                        pim::set_calendar_sync(tx, calendar, None, None)
                    }
                    Some(Found::File(text, etag)) => {
                        save_file(tx, calendar, &target, etag.as_deref(), text, &me)
                    }
                    None => pim::delete_event(tx, calendar, &target).map(|_| ()),
                }
            })
            .await?;
        Ok(())
    }
}

enum Found {
    Google(Item),
    File(String, Option<String>),
}

type Tx<'a> = flymail_store::rusqlite::Transaction<'a>;

/// Saves an event read from Google; false if there are changes to it still to send.
fn save_google(
    tx: &Tx<'_>,
    calendar: i64,
    item: &Item,
    waiting: &[String],
) -> Result<bool, StoreError> {
    match item {
        Item::Gone(id) => {
            if waiting.contains(id) {
                return Ok(false);
            }
            pim::delete_event(tx, calendar, id)?;
        }
        Item::Event(e) => {
            if waiting.contains(e.series.as_ref().unwrap_or(&e.remote_id)) {
                return Ok(false);
            }
            pim::put_event(tx, calendar, e, None)?;
        }
    }
    Ok(true)
}

fn save_file(
    tx: &Tx<'_>,
    calendar: i64,
    href: &str,
    etag: Option<&str>,
    text: &str,
    me: &str,
) -> Result<(), StoreError> {
    let mut parts: Vec<EventRecord> = ics::open(text)
        .map(|f| ics::read(&f, href, me))
        .unwrap_or_default();
    for p in &mut parts {
        p.etag = etag.map(str::to_owned);
    }
    if parts.is_empty() {
        // Nothing that can be shown, such as a task.
        pim::delete_event(tx, calendar, href)?;
        return Ok(());
    }
    pim::replace_event(tx, calendar, href, &parts, Some(text))
}
