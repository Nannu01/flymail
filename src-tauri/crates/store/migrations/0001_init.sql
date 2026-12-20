-- 0001_init.sql — schema iniziale di Flymail.
-- Fonte: docs/DATA_MODEL.md §3 (estratto automaticamente e poi rivisto).
-- Regola: una migrazione rilasciata non si modifica mai; le correzioni vanno in una nuova.

CREATE TABLE accounts (
  id               INTEGER PRIMARY KEY,
  provider         TEXT NOT NULL CHECK (provider IN ('gmail','icloud','imap')),
  preset           TEXT,                       -- 'timmail', 'polito_studenti', NULL
  email            TEXT NOT NULL,
  display_name     TEXT NOT NULL,              -- nome mostrato nel mittente
  label            TEXT NOT NULL,              -- nome dell'account scelto dall'utente (sidebar, badge)
  color            TEXT NOT NULL,              -- colore scelto dall'utente: 'palette:<nome>' oppure
                                               -- 'oklch(L C H)' personalizzato; le varianti per il tema
                                               -- scuro e gli sfondi tenui sono calcolate dal frontend
  default_signature_new_id   INTEGER REFERENCES signatures(id) ON DELETE SET NULL,
  default_signature_reply_id INTEGER REFERENCES signatures(id) ON DELETE SET NULL,
  sort_order       INTEGER NOT NULL DEFAULT 0,
  enabled          INTEGER NOT NULL DEFAULT 1 CHECK (enabled IN (0,1)),
  status           TEXT NOT NULL DEFAULT 'ok'
                   CHECK (status IN ('ok','syncing','offline','auth_required','error','disabled')),
  status_detail    TEXT,                       -- messaggio leggibile dell'ultimo errore
  sync_window_days INTEGER NOT NULL DEFAULT 90,-- sync iniziale; il resto in backfill
  archive_folder_id INTEGER,                   -- per IMAP senza SPECIAL-USE \Archive
  created_at       INTEGER NOT NULL,
  updated_at       INTEGER NOT NULL
);
CREATE UNIQUE INDEX accounts_email_provider ON accounts(provider, email);

-- Un record per ruolo: imap, smtp, caldav, carddav. Gmail/Google non ne ha (usa le API).
CREATE TABLE account_servers (
  id             INTEGER PRIMARY KEY,
  account_id     INTEGER NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
  role           TEXT NOT NULL CHECK (role IN ('imap','smtp','caldav','carddav')),
  host           TEXT NOT NULL,
  port           INTEGER NOT NULL,
  security       TEXT NOT NULL CHECK (security IN ('implicit','starttls','plain')),
  username       TEXT NOT NULL,
  auth_mech      TEXT NOT NULL DEFAULT 'auto'
                 CHECK (auth_mech IN ('auto','plain','login','cram_md5','xoauth2','oauthbearer')),
  tls_mode       TEXT NOT NULL DEFAULT 'modern' CHECK (tls_mode IN ('modern','legacy')),
  legacy_config  TEXT,                         -- JSON LegacyTlsConfig, NULL se modern
  url            TEXT,                         -- per caldav/carddav: URL base scoperto
  capabilities   TEXT,                         -- JSON: ultime CAPABILITY/EHLO viste
  last_tls_report TEXT,                        -- JSON TlsReport dell'ultima connessione
  UNIQUE (account_id, role)
);
-- Il segreto (password, password per app) è nel portachiavi: chiave "<account_id>:<role>-password".
-- Il refresh token OAuth è in "<account_id>:oauth-refresh".

-- Impronte certificati per il TOFU (solo account legacy con verifica 'tofu').
CREATE TABLE tls_pins (
  id            INTEGER PRIMARY KEY,
  account_id    INTEGER NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
  host          TEXT NOT NULL,
  port          INTEGER NOT NULL,
  spki_sha256   TEXT NOT NULL,                 -- impronta della chiave pubblica (sopravvive ai rinnovi con stessa chiave)
  cert_sha256   TEXT NOT NULL,                 -- impronta del certificato completo (mostrata all'utente)
  subject       TEXT, issuer TEXT,
  not_after     INTEGER,
  first_seen    INTEGER NOT NULL,
  last_seen     INTEGER NOT NULL,
  UNIQUE (account_id, host, port)
);

CREATE TABLE folders (
  id             INTEGER PRIMARY KEY,
  account_id     INTEGER NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
  kind           TEXT NOT NULL CHECK (kind IN ('folder','label')),  -- label = Gmail
  remote_id      TEXT NOT NULL,                -- percorso IMAP (UTF-7 decodificato) o ID etichetta Gmail
  name           TEXT NOT NULL,                -- nome mostrato
  parent_id      INTEGER REFERENCES folders(id) ON DELETE CASCADE,
  delimiter      TEXT,
  role           TEXT CHECK (role IN ('inbox','sent','drafts','trash','spam','archive','all',
                                      'starred','important','custom')),
  color          TEXT,                         -- colore etichetta Gmail
  selectable     INTEGER NOT NULL DEFAULT 1,
  subscribed     INTEGER NOT NULL DEFAULT 1,
  hidden         INTEGER NOT NULL DEFAULT 0,
  -- stato di sync IMAP
  uidvalidity    INTEGER,
  uidnext        INTEGER,
  highest_modseq INTEGER,
  last_full_check_at INTEGER,
  -- contatori denormalizzati (aggiornati da trigger)
  total_count    INTEGER NOT NULL DEFAULT 0,
  unread_count   INTEGER NOT NULL DEFAULT 0,
  UNIQUE (account_id, remote_id)
);
CREATE INDEX folders_role ON folders(account_id, role);

CREATE TABLE threads (
  id               INTEGER PRIMARY KEY,
  account_id       INTEGER NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
  remote_thread_id TEXT,                       -- threadId Gmail; NULL per IMAP
  subject          TEXT NOT NULL,
  snippet          TEXT NOT NULL DEFAULT '',
  participants     TEXT NOT NULL DEFAULT '[]', -- JSON [{name,email}] in ordine di apparizione, max 8
  last_message_at  INTEGER NOT NULL,
  message_count    INTEGER NOT NULL DEFAULT 0,
  unread_count     INTEGER NOT NULL DEFAULT 0,
  starred          INTEGER NOT NULL DEFAULT 0,
  has_attachments  INTEGER NOT NULL DEFAULT 0,
  has_draft        INTEGER NOT NULL DEFAULT 0,
  category         TEXT NOT NULL DEFAULT 'people', -- categoria dell'ultimo messaggio ricevuto (vedi 3.11)
  attachment_count INTEGER NOT NULL DEFAULT 0,
  attachment_preview TEXT NOT NULL DEFAULT '[]',  -- JSON dei primi 2 allegati non inline
                                                  -- [{name, kind, size}]: chip nella lista senza join
  last_sender_addr TEXT,                          -- per l'avatar della riga
  UNIQUE (account_id, remote_thread_id)
);
CREATE INDEX threads_account_date ON threads(account_id, last_message_at DESC, id DESC);

-- Tabella "stretta": solo ciò che serve a liste e filtri. I corpi stanno in message_bodies.
CREATE TABLE messages (
  id              INTEGER PRIMARY KEY,
  account_id      INTEGER NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
  thread_id       INTEGER NOT NULL REFERENCES threads(id) ON DELETE CASCADE,
  remote_id       TEXT,                        -- ID messaggio Gmail; NULL per IMAP (usa message_folders.uid)
  message_id_hdr  TEXT,                        -- header Message-ID (senza <>)
  in_reply_to     TEXT,
  references_hdr  TEXT,                        -- JSON array
  subject         TEXT NOT NULL DEFAULT '',
  from_name       TEXT, from_addr TEXT,
  to_list         TEXT NOT NULL DEFAULT '[]',  -- JSON [{name,email}]
  cc_list         TEXT NOT NULL DEFAULT '[]',
  bcc_list        TEXT NOT NULL DEFAULT '[]',
  reply_to        TEXT NOT NULL DEFAULT '[]',
  sent_at         INTEGER,                     -- header Date
  received_at     INTEGER NOT NULL,            -- INTERNALDATE / internalDate
  snippet         TEXT NOT NULL DEFAULT '',
  size_bytes      INTEGER,
  is_read         INTEGER NOT NULL DEFAULT 0,
  is_starred      INTEGER NOT NULL DEFAULT 0,
  is_answered     INTEGER NOT NULL DEFAULT 0,
  is_draft        INTEGER NOT NULL DEFAULT 0,
  has_attachments INTEGER NOT NULL DEFAULT 0,
  has_calendar_invite INTEGER NOT NULL DEFAULT 0,
  list_unsubscribe TEXT,
  list_id         TEXT,                        -- header List-Id (mailing list)
  is_automated    INTEGER NOT NULL DEFAULT 0,  -- Auto-Submitted, Precedence: bulk/list, noreply…
  category        TEXT NOT NULL DEFAULT 'people'
                  CHECK (category IN ('people','communications','notifications','newsletters')),
  category_source TEXT NOT NULL DEFAULT 'heuristic'
                  CHECK (category_source IN ('user','rule','provider','heuristic')),
  body_state      TEXT NOT NULL DEFAULT 'none' CHECK (body_state IN ('none','fetching','full','error')),
  modseq          INTEGER,
  UNIQUE (account_id, remote_id)
);
CREATE INDEX messages_thread ON messages(thread_id, received_at);
CREATE INDEX messages_msgid ON messages(account_id, message_id_hdr);
CREATE INDEX messages_from ON messages(from_addr);
CREATE INDEX messages_unread ON messages(account_id, is_read) WHERE is_read = 0;

CREATE TABLE message_bodies (
  message_id   INTEGER PRIMARY KEY REFERENCES messages(id) ON DELETE CASCADE,
  raw_mime     BLOB,                           -- RFC 822 originale, compresso zstd (NULL per messaggi enormi: on-demand)
  text_plain   TEXT,                           -- testo estratto (usato per FTS e per MCP)
  html_safe    TEXT,                           -- HTML già sanitizzato da ammonia, immagini remote come segnaposto
  remote_images TEXT NOT NULL DEFAULT '[]',    -- JSON degli URL rimossi, per "carica immagini"
  trackers_blocked INTEGER NOT NULL DEFAULT 0,
  sanitizer_version INTEGER NOT NULL           -- se cambia la policy, si risanitizza da raw_mime
);

-- Appartenenza a cartelle/etichette. Gmail: più righe per messaggio (uid NULL).
-- IMAP: una riga per copia del messaggio in una cartella, con il suo UID.
CREATE TABLE message_folders (
  message_id INTEGER NOT NULL REFERENCES messages(id) ON DELETE CASCADE,
  folder_id  INTEGER NOT NULL REFERENCES folders(id) ON DELETE CASCADE,
  uid        INTEGER,
  PRIMARY KEY (message_id, folder_id)
) WITHOUT ROWID;
CREATE UNIQUE INDEX message_folders_uid ON message_folders(folder_id, uid) WHERE uid IS NOT NULL;
CREATE INDEX message_folders_folder ON message_folders(folder_id, message_id);

-- Vista materializzata "thread in cartella", per aprire una cartella con un solo indice.
CREATE TABLE thread_folders (
  thread_id       INTEGER NOT NULL REFERENCES threads(id) ON DELETE CASCADE,
  folder_id       INTEGER NOT NULL REFERENCES folders(id) ON DELETE CASCADE,
  last_message_at INTEGER NOT NULL,
  unread          INTEGER NOT NULL DEFAULT 0,
  category        TEXT NOT NULL,               -- copia di threads.category, per la Smart Inbox
  PRIMARY KEY (folder_id, last_message_at DESC, thread_id)
) WITHOUT ROWID;
CREATE INDEX thread_folders_thread ON thread_folders(thread_id);
-- Sezioni della Smart Inbox: "i 5 thread più recenti di Newsletter nella INBOX" = una lettura d'indice.
CREATE INDEX thread_folders_category ON thread_folders(folder_id, category, unread, last_message_at DESC);

CREATE TABLE attachments (
  id          INTEGER PRIMARY KEY,
  message_id  INTEGER NOT NULL REFERENCES messages(id) ON DELETE CASCADE,
  part_id     TEXT NOT NULL,                   -- percorso MIME (es. "2.1") o attachmentId Gmail
  filename    TEXT,
  mime_type   TEXT NOT NULL,
  size_bytes  INTEGER,
  content_id  TEXT,                            -- per immagini inline cid:
  is_inline   INTEGER NOT NULL DEFAULT 0,
  kind        TEXT NOT NULL DEFAULT 'other',   -- 'pdf','document','spreadsheet','presentation','image',
                                               -- 'video','audio','archive','code','text','calendar',
                                               -- 'contact','signed','executable','other' (UI_SPEC §6)
  thumbnail   BLOB,                            -- miniatura WebP per le immagini (generata al download)
  cache_path  TEXT,                            -- file cifrato nella cache, se scaricato
  sha256      TEXT
);
CREATE INDEX attachments_message ON attachments(message_id);

CREATE VIRTUAL TABLE messages_fts USING fts5(
  subject, from_text, to_text, body, attachments,
  content='',                                 -- contentless: il testo vive già in messages/message_bodies
  contentless_delete=1,                       -- SQLite >= 3.43: permette DELETE su contentless
  tokenize = "unicode61 remove_diacritics 2",
  prefix = '2 3 4'
);
-- rowid di messages_fts = messages.id; aggiornato dallo scrittore quando arriva il corpo.

CREATE TABLE drafts (
  id              INTEGER PRIMARY KEY,
  account_id      INTEGER NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
  message_id      INTEGER REFERENCES messages(id) ON DELETE SET NULL, -- copia sincronizzata sul server
  remote_draft_id TEXT,                         -- draftId Gmail
  mode            TEXT NOT NULL CHECK (mode IN ('new','reply','reply_all','forward')),
  source_message_id INTEGER REFERENCES messages(id) ON DELETE SET NULL,
  to_list TEXT NOT NULL DEFAULT '[]', cc_list TEXT NOT NULL DEFAULT '[]', bcc_list TEXT NOT NULL DEFAULT '[]',
  subject         TEXT NOT NULL DEFAULT '',
  body_html       TEXT NOT NULL DEFAULT '',
  body_text       TEXT,                         -- generato dall'HTML se NULL
  attachments     TEXT NOT NULL DEFAULT '[]',   -- JSON [{path|attachment_id, filename, mime, size}]
  signature_id    INTEGER REFERENCES signatures(id) ON DELETE SET NULL,
  created_by      TEXT NOT NULL DEFAULT 'user', -- 'user' | 'mcp:<profile_id>'
  state           TEXT NOT NULL DEFAULT 'editing'
                  CHECK (state IN ('editing','queued','sending','sent','failed')),
  send_at         INTEGER,                      -- invio programmato / finestra annullamento
  updated_at      INTEGER NOT NULL,
  synced_at       INTEGER                       -- ultima copia caricata sul server
);

-- Libreria di firme. Le predefinite per account stanno in accounts.default_signature_new_id
-- e accounts.default_signature_reply_id (una per i nuovi messaggi, una per risposte/inoltri).
CREATE TABLE signatures (
  id          INTEGER PRIMARY KEY,
  name        TEXT NOT NULL,
  body_html   TEXT NOT NULL,                    -- immagini incluse come data: o cid: al momento dell'invio
  placement   TEXT NOT NULL DEFAULT 'below_reply' CHECK (placement IN ('above_quote','below_reply')),
  sort_order  INTEGER NOT NULL DEFAULT 0,
  updated_at  INTEGER NOT NULL
);

CREATE TABLE templates (
  id          INTEGER PRIMARY KEY,
  name        TEXT NOT NULL,
  subject     TEXT NOT NULL DEFAULT '',
  body_html   TEXT NOT NULL,                    -- può contenere {{nome}}, {{cognome}}, {{email}},
                                                -- {{mio_nome}}, {{data}}, {{oggi}}
  attachments TEXT NOT NULL DEFAULT '[]',       -- JSON [{blob_key, filename, mime, size}]: file copiati nella
                                                -- cache cifrata, così il modello non dipende dal file originale
  account_id  INTEGER REFERENCES accounts(id) ON DELETE SET NULL, -- account "Da" suggerito, opzionale
  use_count   INTEGER NOT NULL DEFAULT 0,       -- per ordinare i modelli più usati in cima
  sort_order  INTEGER NOT NULL DEFAULT 0,
  created_at  INTEGER NOT NULL,
  updated_at  INTEGER NOT NULL
);

CREATE TABLE pending_ops (
  id            INTEGER PRIMARY KEY,
  account_id    INTEGER NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
  kind          TEXT NOT NULL,   -- 'set_flags','move','set_labels','archive','trash','restore',
                                 -- 'delete_permanently','send','save_draft','delete_draft',
                                 -- 'event_upsert','event_delete','event_rsvp',
                                 -- 'contact_upsert','contact_delete'
  target_key    TEXT NOT NULL,   -- es. 'msg:812' — serializza le op sullo stesso oggetto
  payload       TEXT NOT NULL,   -- JSON specifico del kind (include lo stato precedente per il rollback)
  origin        TEXT NOT NULL CHECK (origin IN ('user','mcp')),
  audit_id      INTEGER REFERENCES audit_log(id),
  state         TEXT NOT NULL DEFAULT 'queued'
                CHECK (state IN ('queued','running','done','failed','cancelled')),
  not_before    INTEGER NOT NULL,              -- ritardo invio / backoff
  attempts      INTEGER NOT NULL DEFAULT 0,
  last_error    TEXT,
  created_at    INTEGER NOT NULL,
  updated_at    INTEGER NOT NULL
);
CREATE INDEX pending_ops_ready ON pending_ops(account_id, state, not_before);
CREATE INDEX pending_ops_target ON pending_ops(target_key) WHERE state IN ('queued','running');

-- "Carica sempre le immagini da questo mittente"
CREATE TABLE remote_content_allow (
  id         INTEGER PRIMARY KEY,
  scope      TEXT NOT NULL CHECK (scope IN ('sender','domain')),
  value      TEXT NOT NULL,                    -- indirizzo o dominio, minuscolo
  created_at INTEGER NOT NULL,
  UNIQUE (scope, value)
);

-- Cache degli avatar (UI_SPEC §7). Una riga per indirizzo (persone) o per dominio (loghi).
CREATE TABLE avatars (
  key         TEXT PRIMARY KEY,                -- 'email:mario@polito.it' | 'domain:amazon.it'
  source      TEXT NOT NULL CHECK (source IN ('contact','gravatar','libravatar','bimi','favicon','none')),
  shape       TEXT NOT NULL DEFAULT 'circle' CHECK (shape IN ('circle','rounded')), -- persona / brand
  image       BLOB,                            -- WebP 96x96 (NULL se source = 'none')
  etag        TEXT,
  fetched_at  INTEGER NOT NULL,
  expires_at  INTEGER NOT NULL                 -- trovati: +7 giorni; non trovati: +30 giorni
) WITHOUT ROWID;

CREATE TABLE calendars (
  id           INTEGER PRIMARY KEY,
  account_id   INTEGER NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
  remote_id    TEXT NOT NULL,                  -- calendarId Google o href CalDAV
  name         TEXT NOT NULL,
  color        TEXT,
  timezone     TEXT,
  is_primary   INTEGER NOT NULL DEFAULT 0,
  read_only    INTEGER NOT NULL DEFAULT 0,
  visible      INTEGER NOT NULL DEFAULT 1,
  sync_token   TEXT,                           -- syncToken Google / sync-token WebDAV
  ctag         TEXT,
  UNIQUE (account_id, remote_id)
);

CREATE TABLE events (
  id             INTEGER PRIMARY KEY,
  calendar_id    INTEGER NOT NULL REFERENCES calendars(id) ON DELETE CASCADE,
  remote_id      TEXT NOT NULL,                -- id evento Google o href della risorsa .ics
  uid            TEXT NOT NULL,                -- UID iCalendar
  recurrence_id  INTEGER,                      -- per le eccezioni di una serie (istanza modificata)
  etag           TEXT,
  ical_raw       TEXT,                         -- risorsa originale (CalDAV) per non perdere campi sconosciuti
  summary        TEXT NOT NULL DEFAULT '',
  description    TEXT,
  location       TEXT,
  start_at       INTEGER NOT NULL,             -- UTC
  end_at         INTEGER NOT NULL,
  start_tz       TEXT, end_tz TEXT,
  all_day        INTEGER NOT NULL DEFAULT 0,
  rrule          TEXT,                         -- RRULE/RDATE/EXDATE serializzati; NULL se singolo
  status         TEXT CHECK (status IN ('confirmed','tentative','cancelled')),
  transparency   TEXT CHECK (transparency IN ('opaque','transparent')),
  organizer      TEXT,                         -- JSON {name,email}
  attendees      TEXT NOT NULL DEFAULT '[]',   -- JSON [{name,email,role,partstat}]
  my_partstat    TEXT,                         -- risposta dell'utente
  reminders      TEXT NOT NULL DEFAULT '[]',
  conference_url TEXT,
  updated_at     INTEGER NOT NULL,
  UNIQUE (calendar_id, remote_id, recurrence_id)
);
CREATE INDEX events_range ON events(calendar_id, start_at, end_at);
CREATE INDEX events_recurring ON events(calendar_id) WHERE rrule IS NOT NULL;

CREATE TABLE address_books (
  id          INTEGER PRIMARY KEY,
  account_id  INTEGER NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
  remote_id   TEXT NOT NULL,
  name        TEXT NOT NULL,
  read_only   INTEGER NOT NULL DEFAULT 0,
  sync_token  TEXT, ctag TEXT,
  UNIQUE (account_id, remote_id)
);

CREATE TABLE contacts (
  id              INTEGER PRIMARY KEY,
  address_book_id INTEGER NOT NULL REFERENCES address_books(id) ON DELETE CASCADE,
  remote_id       TEXT NOT NULL,               -- resourceName People API o href .vcf
  etag            TEXT,
  vcard_raw       TEXT,                        -- originale per CardDAV
  display_name    TEXT NOT NULL,
  given_name      TEXT, family_name TEXT, nickname TEXT,
  organization    TEXT, job_title TEXT,
  phones          TEXT NOT NULL DEFAULT '[]',  -- JSON [{label,value}]
  addresses       TEXT NOT NULL DEFAULT '[]',
  birthday        TEXT,
  notes           TEXT,
  photo           BLOB,                        -- miniatura 96x96 WebP
  updated_at      INTEGER NOT NULL,
  UNIQUE (address_book_id, remote_id)
);

CREATE TABLE contact_emails (
  contact_id INTEGER NOT NULL REFERENCES contacts(id) ON DELETE CASCADE,
  email      TEXT NOT NULL COLLATE NOCASE,
  label      TEXT,
  is_primary INTEGER NOT NULL DEFAULT 0,
  PRIMARY KEY (contact_id, email)
) WITHOUT ROWID;
CREATE INDEX contact_emails_email ON contact_emails(email);

-- Indirizzi usati/ricevuti anche se non in rubrica, per l'autocompletamento.
CREATE TABLE known_addresses (
  email          TEXT PRIMARY KEY COLLATE NOCASE,
  name           TEXT,
  sent_count     INTEGER NOT NULL DEFAULT 0,   -- quante volte l'utente ci ha scritto (peso alto)
  received_count INTEGER NOT NULL DEFAULT 0,
  last_used_at   INTEGER NOT NULL
) WITHOUT ROWID;

CREATE VIRTUAL TABLE contacts_fts USING fts5(
  name, emails, organization,
  content='', contentless_delete=1,
  tokenize="unicode61 remove_diacritics 2", prefix='1 2 3'
);

-- Chiave/valore per lo stato di sync non legato a una cartella o calendario.
CREATE TABLE sync_state (
  account_id INTEGER NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
  scope      TEXT NOT NULL,      -- 'gmail', 'people', 'caldav_home', ...
  key        TEXT NOT NULL,      -- 'history_id', 'sync_token', 'backfill_cursor', ...
  value      TEXT NOT NULL,
  updated_at INTEGER NOT NULL,
  PRIMARY KEY (account_id, scope, key)
) WITHOUT ROWID;

CREATE TABLE mcp_profiles (
  id                 INTEGER PRIMARY KEY,
  name               TEXT NOT NULL,             -- es. "Claude Desktop"
  token_hash         TEXT NOT NULL UNIQUE,      -- SHA-256 esadecimale del token
  token_prefix       TEXT NOT NULL,             -- primi 8 caratteri, per riconoscerlo nella UI
  default_level      TEXT NOT NULL CHECK (default_level IN ('none','read','drafts','confirm','full')),
  allow_delete_permanently INTEGER NOT NULL DEFAULT 0,
  rate_send_per_min    INTEGER NOT NULL DEFAULT 5,
  rate_destructive_per_min INTEGER NOT NULL DEFAULT 30, -- trash, move massivi, delete
  bulk_threshold     INTEGER NOT NULL DEFAULT 10,  -- oltre N oggetti un'azione è "massiva"
  suspended          INTEGER NOT NULL DEFAULT 0,   -- impostato dal kill switch
  created_at         INTEGER NOT NULL,
  last_used_at       INTEGER,
  rotated_at         INTEGER,
  revoked_at         INTEGER                     -- revoca definitiva: il token non vale più
);

-- Eccezioni per account × categoria. Assenza di riga = default_level del profilo.
CREATE TABLE mcp_permissions (
  profile_id INTEGER NOT NULL REFERENCES mcp_profiles(id) ON DELETE CASCADE,
  account_id INTEGER REFERENCES accounts(id) ON DELETE CASCADE,  -- NULL = tutti gli account
  category   TEXT NOT NULL CHECK (category IN ('mail','calendar','contacts')),
  level      TEXT NOT NULL CHECK (level IN ('none','read','drafts','confirm','full'))
);
-- account_id NULL vale "tutti gli account": una PRIMARY KEY non impedirebbe duplicati con NULL.
CREATE UNIQUE INDEX mcp_permissions_unique ON mcp_permissions(profile_id, COALESCE(account_id, 0), category);

CREATE TABLE approvals (
  id          INTEGER PRIMARY KEY,
  profile_id  INTEGER NOT NULL REFERENCES mcp_profiles(id),
  tool        TEXT NOT NULL,
  summary     TEXT NOT NULL,                     -- frase leggibile: "Inviare 'Re: esame' a prof@polito.it"
  args        TEXT NOT NULL,                     -- JSON completo, mostrato nei dettagli
  state       TEXT NOT NULL DEFAULT 'pending'
              CHECK (state IN ('pending','approved','rejected','expired','cancelled')),
  created_at  INTEGER NOT NULL,
  expires_at  INTEGER NOT NULL,                  -- default +5 min
  decided_at  INTEGER
);

CREATE TABLE audit_log (
  id           INTEGER PRIMARY KEY,
  ts           INTEGER NOT NULL,
  profile_id   INTEGER REFERENCES mcp_profiles(id),
  profile_name TEXT NOT NULL,                    -- copiato: resta leggibile anche se il profilo è eliminato
  transport    TEXT NOT NULL CHECK (transport IN ('stdio','http')),
  client_info  TEXT,                             -- nome/versione del client MCP dichiarati all'initialize
  tool         TEXT NOT NULL,
  account_id   INTEGER,
  category     TEXT,
  args         TEXT NOT NULL,                    -- JSON con campi lunghi troncati (corpo email: primi 500 caratteri)
  targets      TEXT NOT NULL DEFAULT '[]',       -- ID toccati, per "annulla" e per i filtri
  outcome      TEXT NOT NULL CHECK (outcome IN ('ok','error','denied','rate_limited',
                                                'pending_approval','approved','rejected','expired')),
  error        TEXT,
  approval_id  INTEGER REFERENCES approvals(id),
  duration_ms  INTEGER
);
CREATE INDEX audit_ts ON audit_log(ts DESC);
CREATE INDEX audit_profile ON audit_log(profile_id, ts DESC);
CREATE INDEX audit_tool ON audit_log(tool, ts DESC);

CREATE TABLE settings (
  key   TEXT PRIMARY KEY,  -- 'theme', 'undo_send_seconds', 'keep_in_tray', 'mcp.http.enabled', ...
  value TEXT NOT NULL      -- JSON
) WITHOUT ROWID;

-- Correzioni dell'utente: "sempre Newsletter per questo mittente/dominio".
CREATE TABLE category_rules (
  id         INTEGER PRIMARY KEY,
  scope      TEXT NOT NULL CHECK (scope IN ('sender','domain','list_id')),
  value      TEXT NOT NULL,                     -- minuscolo
  category   TEXT NOT NULL CHECK (category IN ('people','communications','notifications','newsletters')),
  created_at INTEGER NOT NULL,
  UNIQUE (scope, value)
);
