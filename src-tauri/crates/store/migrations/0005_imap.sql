-- Phase 4: IMAP accounts.
--
-- A message is one row in `messages` even when the server keeps copies of it in several
-- folders. `imap_copies` is what the server has; `message_folders` is what the user sees, with
-- the changes still in the queue applied on top.

-- Name of the folder as the server writes it (modified UTF-7). NULL for Gmail labels, for the
-- synthetic folders, and for those the server does not have yet.
ALTER TABLE folders ADD COLUMN path TEXT;
-- Messages in the folder at the last look, to notice deletions.
ALTER TABLE folders ADD COLUMN exists_count INTEGER NOT NULL DEFAULT 0;
-- History: everything from this UID up is here (headers, then texts). NULL: not started.
ALTER TABLE folders ADD COLUMN headers_below INTEGER;
ALTER TABLE folders ADD COLUMN bodies_below INTEGER;

CREATE TABLE imap_copies (
  folder_id  INTEGER NOT NULL REFERENCES folders(id) ON DELETE CASCADE,
  uid        INTEGER NOT NULL,
  message_id INTEGER NOT NULL REFERENCES messages(id) ON DELETE CASCADE,
  seen       INTEGER NOT NULL DEFAULT 0,
  flagged    INTEGER NOT NULL DEFAULT 0,
  draft      INTEGER NOT NULL DEFAULT 0,
  PRIMARY KEY (folder_id, uid)
) WITHOUT ROWID;
CREATE INDEX imap_copies_message ON imap_copies(message_id);

-- Conversations of IMAP accounts: every Message-ID named by a message leads to its thread, in
-- whatever order the messages arrive.
CREATE TABLE thread_refs (
  account_id INTEGER NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
  msgid      TEXT NOT NULL,
  thread_id  INTEGER NOT NULL REFERENCES threads(id) ON DELETE CASCADE,
  PRIMARY KEY (account_id, msgid)
) WITHOUT ROWID;
CREATE INDEX thread_refs_thread ON thread_refs(thread_id);
