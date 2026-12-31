-- Version 0.11.0: telling when nobody answers, and leaving mailing lists.

-- "Avvisami se non rispondono": days after the message leaves.
ALTER TABLE drafts ADD COLUMN follow_up_days INTEGER;

-- A message that left with that request, until it shows up among the sent ones: then its
-- conversation gets a reminder (`snoozes.waiting_reply`).
CREATE TABLE follow_ups (
  account_id INTEGER NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
  -- `Message-ID`, without angle brackets.
  message_id TEXT NOT NULL,
  until      INTEGER NOT NULL,
  PRIMARY KEY (account_id, message_id)
) WITHOUT ROWID;

-- 1: the conversation stays where it is, and comes to the inbox at `until` only if nobody has
-- answered.
ALTER TABLE snoozes ADD COLUMN waiting_reply INTEGER NOT NULL DEFAULT 0
  CHECK (waiting_reply IN (0,1));

-- The sender takes requests to unsubscribe without opening a page (RFC 8058), and the message
-- really comes from who it says.
ALTER TABLE messages ADD COLUMN one_click_unsubscribe INTEGER NOT NULL DEFAULT 0;
