-- Phase 3 (write): drafts synced with Gmail, attachments of drafts and templates.

-- The message Gmail shows for the draft: it changes at every update of the draft.
ALTER TABLE drafts ADD COLUMN remote_message_id TEXT;
-- The quoted original, kept apart from the text so that the editor cannot spoil it.
ALTER TABLE drafts ADD COLUMN quote_html TEXT NOT NULL DEFAULT '';
-- Why the last attempt to send failed.
ALTER TABLE drafts ADD COLUMN last_error TEXT;

-- Files attached to drafts and templates, encrypted with the rest of the database.
CREATE TABLE blobs (
  key        TEXT PRIMARY KEY,
  data       BLOB NOT NULL,
  created_at INTEGER NOT NULL
);
