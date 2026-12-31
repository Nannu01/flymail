-- Version 0.13.0: what the AI found in the messages.

-- The events of a message (tickets, deliveries, appointments), in JSON; an empty list if it
-- was looked at and there was nothing.
CREATE TABLE message_events (
  message_id INTEGER PRIMARY KEY REFERENCES messages(id) ON DELETE CASCADE,
  found      TEXT NOT NULL,
  looked_at  INTEGER NOT NULL
);
