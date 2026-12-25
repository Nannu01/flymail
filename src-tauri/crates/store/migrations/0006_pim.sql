-- Version 0.5.0: account pictures, calendars and contacts.

-- What stands for the account: 'auto' (the provider's picture, or the initial), 'letter',
-- 'photo' (chosen by the user) or 'icon:<name>'.
ALTER TABLE accounts ADD COLUMN icon TEXT NOT NULL DEFAULT 'auto';
ALTER TABLE accounts ADD COLUMN photo BLOB;                -- chosen by the user, 96x96 WebP
ALTER TABLE accounts ADD COLUMN provider_photo BLOB;       -- from Google or iCloud, 96x96 WebP
ALTER TABLE accounts ADD COLUMN provider_photo_url TEXT;   -- where it came from, to notice changes

-- Logos are now drawn to fit in a circle: ask for them again.
DELETE FROM avatars WHERE key LIKE 'domain:%';

-- The server itself tells the guests of an event (Google, iCloud).
ALTER TABLE calendars ADD COLUMN schedules INTEGER NOT NULL DEFAULT 1;

-- The color chosen here, instead of the server's.
ALTER TABLE calendars ADD COLUMN own_color TEXT;

-- The recurring event a changed or cancelled occurrence belongs to (its `remote_id`).
ALTER TABLE events ADD COLUMN series TEXT;
CREATE INDEX events_uid ON events(uid);
CREATE INDEX events_series ON events(calendar_id, series) WHERE series IS NOT NULL;
CREATE INDEX events_remote ON events(calendar_id, remote_id);

-- Where the picture comes from. `photo` stays NULL until it is downloaded, and is empty if it
-- cannot be.
ALTER TABLE contacts ADD COLUMN photo_url TEXT;
ALTER TABLE contact_emails ADD COLUMN position INTEGER NOT NULL DEFAULT 0;
-- A few thousand contacts are searched faster in memory.
DROP TABLE contacts_fts;

-- Changes to events and contacts still to send, in order. The server's version of an object
-- does not replace the local one while it has some.
CREATE TABLE pim_ops (
  id          INTEGER PRIMARY KEY,
  account_id  INTEGER NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
  kind        TEXT NOT NULL CHECK (kind IN ('event','contact')),
  container   INTEGER NOT NULL,   -- calendar or address book
  target      TEXT NOT NULL,      -- remote id of the event (of the whole series) or contact
  payload     TEXT NOT NULL,      -- JSON
  created_at  INTEGER NOT NULL
);
CREATE INDEX pim_ops_account ON pim_ops(account_id, id);
CREATE INDEX pim_ops_target ON pim_ops(container, target);

-- What the user did about an invitation that is not in the calendars of its account: their
-- answer, and the copy of the event they keep.
CREATE TABLE invites (
  account_id  INTEGER NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
  uid         TEXT NOT NULL,
  occurrence  INTEGER NOT NULL DEFAULT 0,   -- of a series, by when it was planned; 0 for all
  answer      TEXT,                         -- PARTSTAT
  event_id    INTEGER REFERENCES events(id) ON DELETE SET NULL,
  PRIMARY KEY (account_id, uid, occurrence)
) WITHOUT ROWID;
CREATE INDEX invites_event ON invites(event_id) WHERE event_id IS NOT NULL;
