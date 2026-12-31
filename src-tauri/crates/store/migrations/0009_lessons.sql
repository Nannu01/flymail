-- What the app learns from the user's corrections (docs/ARCHITECTURE.md §4.7).

-- "This one is a notification": it holds for the next ones like it, not for the whole sender.
CREATE TABLE lessons (
  id         INTEGER PRIMARY KEY,
  sender     TEXT NOT NULL,                     -- lower case
  subject    TEXT NOT NULL,                     -- the words that matter, '' if none
  category   TEXT NOT NULL CHECK (category IN ('people','communications','notifications','newsletters')),
  was        TEXT CHECK (was IN ('people','communications','notifications','newsletters')),
                                                -- what the classifier said; NULL = not known
  created_at INTEGER NOT NULL,
  UNIQUE (sender, subject)
);

-- "It is spam" and "it is not spam".
CREATE TABLE spam_lessons (
  sender     TEXT PRIMARY KEY,                  -- lower case
  spam       INTEGER NOT NULL CHECK (spam IN (0,1)),
  created_at INTEGER NOT NULL
) WITHOUT ROWID;
