-- Version 0.13.3: what the AI found is the same on every device.

-- `key` stands for the message on any device (`found::key_of`); empty if it has no Message-ID.
ALTER TABLE message_events ADD COLUMN key TEXT;
-- The user said so: it wins over what a model reads.
ALTER TABLE message_events ADD COLUMN sure INTEGER NOT NULL DEFAULT 0;
-- Who looked at it; NULL is this device.
ALTER TABLE message_events ADD COLUMN device TEXT;
-- The other devices know it.
ALTER TABLE message_events ADD COLUMN told INTEGER NOT NULL DEFAULT 0;
UPDATE message_events SET sure = 1 WHERE EXISTS (
  SELECT 1 FROM json_each(found) f
  WHERE json_extract(f.value, '$.state') IN ('dismissed', 'done')
     OR json_extract(f.value, '$.was') IS NOT NULL);
CREATE INDEX message_events_key ON message_events (key);
CREATE INDEX message_events_told ON message_events (told) WHERE told = 0;

-- From the other devices, about messages that are not here yet.
CREATE TABLE waiting_events (
  key       TEXT PRIMARY KEY,
  found     TEXT NOT NULL,
  looked_at INTEGER NOT NULL,
  sure      INTEGER NOT NULL,
  device    TEXT,
  told      INTEGER NOT NULL DEFAULT 1
) WITHOUT ROWID;

-- Pages of findings already read, or written from here, by name.
CREATE TABLE device_pages (name TEXT PRIMARY KEY) WITHOUT ROWID;
