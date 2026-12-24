-- Version 0.3.1: "Ricorda dopo", and trashed messages out of every other folder.

-- A conversation put off until later: it leaves the inbox of this computer until `until`,
-- then comes back on top. The server knows nothing about it.
CREATE TABLE snoozes (
  thread_id       INTEGER PRIMARY KEY REFERENCES threads(id) ON DELETE CASCADE,
  until           INTEGER NOT NULL,
  -- Latest message when it was put off: a newer one brings the conversation back at once.
  last_message_at INTEGER NOT NULL,
  returned        INTEGER NOT NULL DEFAULT 0 CHECK (returned IN (0,1)),
  created_at      INTEGER NOT NULL
);
CREATE INDEX snoozes_due ON snoozes(returned, until);

-- Gmail leaves SENT, DRAFT, STARRED and the user's labels on a trashed message, but shows it
-- in the trash only. `refresh_threads` now does the same; this fixes the rows already there.
DELETE FROM thread_folders
WHERE folder_id IN (SELECT id FROM folders WHERE COALESCE(role, 'custom') NOT IN ('trash', 'spam'))
  AND thread_id IN (
    SELECT m.thread_id FROM folders f
    JOIN message_folders mf ON mf.folder_id = f.id
    JOIN messages m ON m.id = mf.message_id
    WHERE f.role IN ('trash', 'spam'))
  AND NOT EXISTS (
    SELECT 1 FROM messages m
    JOIN message_folders mf ON mf.message_id = m.id AND mf.folder_id = thread_folders.folder_id
    WHERE m.thread_id = thread_folders.thread_id
      AND NOT EXISTS (
        SELECT 1 FROM message_folders o JOIN folders g ON g.id = o.folder_id
        WHERE o.message_id = m.id AND g.role IN ('trash', 'spam')));
