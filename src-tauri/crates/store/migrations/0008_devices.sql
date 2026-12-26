-- Sync of settings, signatures, templates and reminders between the user's devices
-- (docs/ARCHITECTURE.md §4.9).

-- This device: its id and name, the account that holds the folder, what was read so far.
CREATE TABLE device_state (
  key   TEXT PRIMARY KEY,
  value TEXT NOT NULL
) WITHOUT ROWID;

-- One row per shared thing. The latest change wins, one key at a time.
CREATE TABLE device_records (
  key    TEXT PRIMARY KEY,                     -- 'settings/appearance.theme', 'signature/<uid>', ...
  value  TEXT,                                 -- JSON; NULL = deleted
  stamp  INTEGER NOT NULL,                     -- when it changed (milliseconds)
  device TEXT NOT NULL,                        -- where it changed: decides between equal stamps
  local  TEXT,                                 -- JSON of what this device has, as last seen;
                                               -- NULL = nothing. A difference is a change made here
  todo   INTEGER NOT NULL DEFAULT 0 CHECK (todo IN (0,1)),   -- not applied here yet
  hidden INTEGER NOT NULL DEFAULT 0 CHECK (hidden IN (0,1))  -- account removed from this device
) WITHOUT ROWID;

-- Content of the files of the templates, so that it is hashed only once.
CREATE TABLE device_files (
  blob_key TEXT PRIMARY KEY,
  sha      TEXT NOT NULL
) WITHOUT ROWID;

-- The same signature or template on every device.
ALTER TABLE signatures ADD COLUMN uid TEXT;
ALTER TABLE templates ADD COLUMN uid TEXT;
CREATE UNIQUE INDEX signatures_uid ON signatures(uid) WHERE uid IS NOT NULL;
CREATE UNIQUE INDEX templates_uid ON templates(uid) WHERE uid IS NOT NULL;

-- Conversations moved by hand to another category are few among many messages.
CREATE INDEX messages_user_category ON messages(id) WHERE category_source = 'user';
