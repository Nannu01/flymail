# Flymail — Modello dei dati

> Stato: **approvato (fase 0, 2026-12-20)**. Si aggiorna durante lo sviluppo: le decisioni nuove vanno in ARCHITECTURE.md §8.

## 1. Convenzioni

- **Database**: un file `flymail.db` nella cartella dati dell'app (`~/Library/Application Support/dev.flymail.desktop/` su macOS, `%APPDATA%\dev.flymail.desktop\` su Windows), cifrato con **SQLCipher** (chiave nel portachiavi, vedi [SECURITY.md](SECURITY.md#2-gestione-dei-segreti)).
- **PRAGMA per connessione**: `journal_mode=WAL`, `synchronous=NORMAL`, `foreign_keys=ON`, `temp_store=MEMORY`, `cache_size=-65536` (64 MB), `mmap_size` disabilitato (incompatibile con la cifratura di pagina).
- **ID**: `INTEGER PRIMARY KEY` locali (alias del rowid, i più veloci). Gli ID remoti (ID Gmail, UID IMAP, href CalDAV) stanno in colonne separate. Verso MCP e UI gli ID locali sono esposti come stringhe opache con prefisso (`acc_3`, `thr_812`, `msg_9921`, `evt_44`, `con_7`).
- **Tempo**: tutte le date sono `INTEGER` in millisecondi Unix UTC. Il fuso orario originale, dove serve, sta in una colonna `*_tz` (IANA, es. `Europe/Rome`).
- **JSON**: liste piccole e raramente filtrate (destinatari, partecipanti) sono `TEXT` JSON; tutto ciò che si filtra ha colonne o tabelle proprie.
- **Eliminazioni**: i messaggi rimossi dal server vengono eliminati fisicamente (la cache non è fonte di verità); le entità locali con storia (audit, approvazioni) non si cancellano mai, si fa solo *retention* configurabile.
- **Booleani**: `INTEGER NOT NULL DEFAULT 0 CHECK (x IN (0,1))`.

## 2. Diagramma

```mermaid
erDiagram
  accounts ||--o{ account_servers : ha
  accounts ||--o{ folders : ha
  accounts ||--o{ threads : ha
  threads ||--o{ messages : contiene
  messages ||--|| message_bodies : corpo
  messages ||--o{ attachments : ha
  messages ||--o{ message_folders : "sta in"
  folders ||--o{ message_folders : contiene
  accounts ||--o{ drafts : ha
  accounts }o--o| signatures : "firme predefinite"
  templates }o--o| accounts : "account predefinito"
  category_rules ||--o{ messages : classifica
  accounts ||--o{ pending_ops : coda
  accounts ||--o{ calendars : ha
  calendars ||--o{ events : contiene
  accounts ||--o{ address_books : ha
  address_books ||--o{ contacts : contiene
  contacts ||--o{ contact_emails : ha
  mcp_profiles ||--o{ mcp_permissions : definisce
  mcp_profiles ||--o{ audit_log : genera
  mcp_profiles ||--o{ approvals : richiede
```

## 3. Schema SQL

### 3.1 Account e connessioni

```sql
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
  use_mail         INTEGER NOT NULL DEFAULT 1, -- che cosa si usa dell'account (migrazione 0007)
  use_calendar     INTEGER NOT NULL DEFAULT 1,
  use_contacts     INTEGER NOT NULL DEFAULT 1,
  status           TEXT NOT NULL DEFAULT 'ok'
                   CHECK (status IN ('ok','syncing','offline','auth_required','error','disabled')),
  status_detail    TEXT,                       -- messaggio leggibile dell'ultimo errore
  icon             TEXT NOT NULL DEFAULT 'auto', -- 'auto' | 'letter' | 'photo' | 'icon:<nome>'
  photo            BLOB,                       -- scelta dall'utente, 96x96 WebP
  provider_photo   BLOB,                       -- da Google o iCloud
  provider_photo_url TEXT,                     -- da dove viene, per accorgersi se cambia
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
-- Il segreto (password, password per app) è nel portachiavi: chiave "<account_id>:<role>-password";
-- quella SMTP c'è solo se è diversa da quella IMAP.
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
```

Esempio di `legacy_config` (JSON di `LegacyTls`):

```json
{
  "minVersion": "tls12",             // "tls10" | "tls11" | "tls12" | "tls13"
  "secLevel": 1,                     // 0..2 (SECLEVEL di OpenSSL)
  "ciphers": "",                     // vuoto: tutti quelli che il livello ammette
  "verify": "strict"                 // "strict" | "tofu" | "none"
}
```

### 3.2 Cartelle, thread, messaggi

```sql
CREATE TABLE folders (
  id             INTEGER PRIMARY KEY,
  account_id     INTEGER NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
  kind           TEXT NOT NULL CHECK (kind IN ('folder','label')),  -- label = Gmail
  remote_id      TEXT NOT NULL,                -- ruolo ('INBOX', 'SENT'…), 'f:'+percorso, o ID etichetta Gmail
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

-- Migrazione 0005 (IMAP): percorso sul server, NULL per le etichette Gmail e le cartelle che il
-- server non ha ancora; conteggio all'ultimo giro; fin dove è arrivato lo storico.
ALTER TABLE folders ADD COLUMN path TEXT;
ALTER TABLE folders ADD COLUMN exists_count INTEGER NOT NULL DEFAULT 0;
ALTER TABLE folders ADD COLUMN headers_below INTEGER;
ALTER TABLE folders ADD COLUMN bodies_below INTEGER;

-- Le copie di un messaggio sul server. `message_folders` è ciò che vede l'utente: le copie più
-- le modifiche ancora in coda.
CREATE TABLE imap_copies (
  folder_id  INTEGER NOT NULL REFERENCES folders(id) ON DELETE CASCADE,
  uid        INTEGER NOT NULL,
  message_id INTEGER NOT NULL REFERENCES messages(id) ON DELETE CASCADE,
  seen INTEGER NOT NULL DEFAULT 0, flagged INTEGER NOT NULL DEFAULT 0, draft INTEGER NOT NULL DEFAULT 0,
  PRIMARY KEY (folder_id, uid)
) WITHOUT ROWID;

-- Conversazioni IMAP: ogni Message-ID nominato da un messaggio porta al suo thread.
CREATE TABLE thread_refs (
  account_id INTEGER NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
  msgid      TEXT NOT NULL,
  thread_id  INTEGER NOT NULL REFERENCES threads(id) ON DELETE CASCADE,
  PRIMARY KEY (account_id, msgid)
) WITHOUT ROWID;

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
  remote_id       TEXT,                        -- ID messaggio Gmail; per IMAP impronta delle intestazioni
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
  one_click_unsubscribe INTEGER NOT NULL DEFAULT 0, -- RFC 8058, e il mittente è autenticato (0010)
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
```

La paginazione di una cartella è una lettura a *keyset* su `thread_folders`:

```sql
SELECT t.* FROM thread_folders tf JOIN threads t ON t.id = tf.thread_id
WHERE tf.folder_id = ?1 AND (tf.last_message_at, tf.thread_id) < (?2, ?3)
ORDER BY tf.last_message_at DESC, tf.thread_id DESC LIMIT 50;
```

La **posta unificata** usa lo stesso schema con `folder_id IN (… tutte le inbox …)`, unendo le pagine per data. Ogni riga porta `account_id`, da cui il frontend ricava nome e colore dell'account.

Una **sezione della Smart Inbox** aggiunge `AND tf.category = ?4` (e, per il gruppo "Lette", `tf.unread = 0` in tutte le categorie) e usa l'indice `thread_folders_category`.

### 3.3 Ricerca full-text

```sql
CREATE VIRTUAL TABLE messages_fts USING fts5(
  subject, from_text, to_text, body, attachments,
  content='',                                 -- contentless: il testo vive già in messages/message_bodies
  contentless_delete=1,                       -- SQLite >= 3.43: permette DELETE su contentless
  tokenize = "unicode61 remove_diacritics 2",
  prefix = '2 3 4'
);
-- rowid di messages_fts = messages.id; aggiornato dallo scrittore quando arriva il corpo.
```

**Ricerca**: la query `from:mario has:attachment fattura -bozza after:2026-01-01` diventa:

```sql
SELECT m.id FROM messages m
JOIN messages_fts f ON f.rowid = m.id
WHERE messages_fts MATCH 'from_text:mario* AND ("fattura"*) NOT "bozza"'
  AND m.has_attachments = 1
  AND m.received_at >= 1767225600000
ORDER BY m.received_at DESC LIMIT 100;
```

| Operatore | Traduzione |
|---|---|
| `from:` `to:` `cc:` `subject:` | colonna FTS (`from_text`, `to_text`, `subject`) con prefisso |
| `has:attachment` / `has:invite` | `has_attachments = 1` / `has_calendar_invite = 1` |
| `is:unread` `is:read` `is:starred` `is:draft` | colonne booleane |
| `in:inbox` `in:sent` `label:Lavoro` `in:"Posta inviata"` | join su `message_folders` + `folders.role/name` |
| `account:polito` | `accounts.label` o email |
| `category:people` `category:newsletters` (anche in italiano: `categoria:persone`, `categoria:newsletter`, `categoria:notifiche`, `categoria:comunicazioni`) | `messages.category` |
| `has:pdf` `has:image` `has:spreadsheet` … | `EXISTS` su `attachments.kind` |
| `card:treno` `card:pagamento` … e i gruppi `card:dafare` `card:spese` `card:consegne` `card:biglietti` `card:prenotazioni` `card:impegni` (anche `tipo:`) | `EXISTS` su `message_events`, senza le card scartate |
| `before:` `after:` `older_than:7d` `newer_than:1m` | `received_at` |
| `larger:5M` `smaller:100K` | `size_bytes` |
| `filename:relazione` | colonna FTS `attachments` |
| `"frase esatta"`, `-parola`, `OR` | sintassi FTS5 |

Gli operatori hanno anche un nome italiano: `da:` `a:` `oggetto:` `file:` `ha:` `è:` `etichetta:` `categoria:` `prima:` `dopo:`. Un operatore con un valore non valido (`is:boh`) viene segnalato all'utente. Spam e cestino sono esclusi se la ricerca non nomina una cartella.

Il testo nudo cerca in tutte le colonne FTS. Prima dei corpi scaricati, la ricerca copre oggetto, mittente e destinatari; per Gmail, se la ricerca locale trova poco, un pulsante "Cerca anche sul server" usa `messages.list?q=`.

### 3.4 Bozze, firme, modelli, coda operazioni

```sql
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
  remote_message_id TEXT,                       -- messaggio che Gmail mostra per la bozza (migrazione 0003)
  quote_html      TEXT NOT NULL DEFAULT '',     -- originale citato, separato dal testo (0003)
  last_error      TEXT,                         -- perché l'ultimo invio non è riuscito (0003)
  send_at         INTEGER,                      -- invio programmato / finestra annullamento
  updated_at      INTEGER NOT NULL,
  synced_at       INTEGER,                      -- ultima copia caricata sul server
  follow_up_days  INTEGER                       -- "Avvisami se non rispondono", in giorni (0010)
);

-- File allegati a bozze e modelli, cifrati con il resto del database (0003).
CREATE TABLE blobs (
  key        TEXT PRIMARY KEY,
  data       BLOB NOT NULL,
  created_at INTEGER NOT NULL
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
```

### 3.5 Privacy

```sql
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
```

### 3.6 Calendario

```sql
CREATE TABLE calendars (
  id           INTEGER PRIMARY KEY,
  account_id   INTEGER NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
  remote_id    TEXT NOT NULL,                  -- calendarId Google o href CalDAV
  name         TEXT NOT NULL,
  color        TEXT,                           -- del server
  own_color    TEXT,                           -- scelto qui: vince
  timezone     TEXT,
  is_primary   INTEGER NOT NULL DEFAULT 0,
  read_only    INTEGER NOT NULL DEFAULT 0,
  visible      INTEGER NOT NULL DEFAULT 1,
  sync_token   TEXT,                           -- syncToken Google / sync-token WebDAV
  ctag         TEXT,
  schedules    INTEGER NOT NULL DEFAULT 1,     -- il server avvisa da solo gli invitati
  UNIQUE (account_id, remote_id)
);

CREATE TABLE events (
  id             INTEGER PRIMARY KEY,
  calendar_id    INTEGER NOT NULL REFERENCES calendars(id) ON DELETE CASCADE,
  remote_id      TEXT NOT NULL,                -- id evento Google o href della risorsa .ics
  uid            TEXT NOT NULL,                -- UID iCalendar
  series         TEXT,                         -- remote_id della serie, per le eccezioni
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
```

Le serie ricorrenti si espandono in lettura per la finestra richiesta (mese visibile ± 1 settimana) con `rrule`, applicando le eccezioni (`recurrence_id`) e le `EXDATE`.

```sql
-- Modifiche a eventi e contatti ancora da mandare, in ordine.
CREATE TABLE pim_ops (
  id          INTEGER PRIMARY KEY,
  account_id  INTEGER NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
  kind        TEXT NOT NULL CHECK (kind IN ('event','contact')),
  container   INTEGER NOT NULL,                -- calendario o rubrica
  target      TEXT NOT NULL,                   -- remote_id dell'evento (o della serie) o del contatto
  payload     TEXT NOT NULL,                   -- JSON
  created_at  INTEGER NOT NULL
);

-- Che cosa ha fatto l'utente di un invito che non è nei calendari del suo account.
CREATE TABLE invites (
  account_id  INTEGER NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
  uid         TEXT NOT NULL,
  occurrence  INTEGER NOT NULL DEFAULT 0,      -- di una serie; 0 = tutta
  answer      TEXT,                            -- PARTSTAT
  event_id    INTEGER REFERENCES events(id) ON DELETE SET NULL,  -- la copia
  PRIMARY KEY (account_id, uid, occurrence)
) WITHOUT ROWID;
```

### 3.7 Contatti

```sql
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
  photo           BLOB,                        -- miniatura 96x96 WebP; vuota se non si può avere
  photo_url       TEXT,                        -- da dove viene
  updated_at      INTEGER NOT NULL,
  UNIQUE (address_book_id, remote_id)
);

CREATE TABLE contact_emails (
  contact_id INTEGER NOT NULL REFERENCES contacts(id) ON DELETE CASCADE,
  email      TEXT NOT NULL COLLATE NOCASE,
  label      TEXT,
  is_primary INTEGER NOT NULL DEFAULT 0,
  position   INTEGER NOT NULL DEFAULT 0,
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
```

La ricerca nella rubrica avviene in memoria. L'autocompletamento unisce `contact_emails` e `known_addresses`, ordinando per `sent_count` e recenza.

### 3.8 Sync generico

```sql
-- Chiave/valore per lo stato di sync non legato a una cartella o calendario.
CREATE TABLE sync_state (
  account_id INTEGER NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
  scope      TEXT NOT NULL,      -- 'gmail', 'people', 'caldav_home', ...
  key        TEXT NOT NULL,      -- 'history_id', 'sync_token', 'backfill_cursor', ...
  value      TEXT NOT NULL,
  updated_at INTEGER NOT NULL,
  PRIMARY KEY (account_id, scope, key)
) WITHOUT ROWID;
```

### 3.9 MCP: profili, permessi, approvazioni, audit

```sql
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
  duration_ms  INTEGER,
  undo         TEXT,                             -- JSON: come tornare indietro, se si può (0007)
  undone_at    INTEGER
);
CREATE INDEX audit_ts ON audit_log(ts DESC);
CREATE INDEX audit_profile ON audit_log(profile_id, ts DESC);
CREATE INDEX audit_tool ON audit_log(tool, ts DESC);
```

### 3.10 Impostazioni

```sql
CREATE TABLE settings (
  key   TEXT PRIMARY KEY,  -- 'theme', 'undo_send_seconds', 'keep_in_tray', 'mcp.http.enabled', ...
  value TEXT NOT NULL      -- JSON
) WITHOUT ROWID;
```

**Backup prima delle migrazioni**: se all'apertura lo schema del DB è più vecchio dell'ultima migrazione, prima di migrare il file viene copiato (dopo un checkpoint del WAL, quindi completo e ancora cifrato) in `backups/flymail-v<versione>-<data>.db` nella cartella dati; si tengono gli ultimi 3. Un DB nuovo non ha bisogno di backup.

Le impostazioni sono **tipizzate in Rust** (una `struct Settings` con valori di default e validazione, generata anche in TypeScript): la tabella salva solo i valori diversi dal default, così aggiungere un'impostazione non richiede migrazioni. Alcuni esempi delle chiavi (elenco completo in [UI_SPEC.md §12](UI_SPEC.md#12-impostazioni)):

```json
{
  "appearance.theme": "system",
  "appearance.accent": "oklch(0.55 0.19 260)",
  "appearance.density": "comfortable",
  "appearance.account_indicator": "stripe",
  "inbox.mode": "sections",
  "inbox.sections": ["people", "communications", "notifications", "newsletters", "read"],
  "inbox.section_size": 5,
  "gestures.swipe": {
    "right_short": "toggle_read", "right_long": "star",
    "left_short": "archive",      "left_long": "trash",
    "sensitivity": 1.0, "mouse_drag": false
  },
  "compose.undo_send_seconds": 10,
  "updates.auto_check": true,
  "privacy.avatar_sources": ["contact", "gravatar", "libravatar", "bimi", "favicon"]
}
```

### 3.11 Smart Inbox: regole di categoria

```sql
-- Correzioni dell'utente: "sempre Newsletter per questo mittente/dominio".
CREATE TABLE category_rules (
  id         INTEGER PRIMARY KEY,
  scope      TEXT NOT NULL CHECK (scope IN ('sender','domain','list_id')),
  value      TEXT NOT NULL,                     -- minuscolo
  category   TEXT NOT NULL CHECK (category IN ('people','communications','notifications','newsletters')),
  created_at INTEGER NOT NULL,
  UNIQUE (scope, value)
);
```

La categoria è calcolata **all'arrivo** del messaggio (nella stessa transazione dello scrittore) e salvata in `messages.category` con la sua origine (`category_source`): `user` (spostato a mano) > `rule` > `provider` (categorie Gmail) > `heuristic`. Una nuova regola ricategorizza subito i messaggi esistenti di quel mittente, tranne quelli con origine `user`. L'algoritmo è descritto in [ARCHITECTURE.md §4.7](ARCHITECTURE.md#47-classificatore-smart-inbox).

**Ciò che l'app impara** (migrazione 0009): `lessons` (mittente, parole dell'oggetto, categoria, che cosa aveva detto il classificatore) e `spam_lessons` (mittente, spam sì o no). Al massimo 30 lezioni per mittente; una regola «sempre» cancella quelle del suo mittente o dominio. Passano da un dispositivo all'altro come `lesson/<mittente>/<parole>` e `spam/<mittente>`. In `messages` un messaggio classificato da una lezione ha origine `rule` e motivo `learned:subject` o `learned:sender`.

**In attesa di risposta** (migrazione 0010): `follow_ups` (account, `Message-ID`, scadenza) contiene le richieste dei messaggi partiti che non sono ancora fra quelli sincronizzati; poi diventano una riga di `snoozes` con `waiting_reply = 1`. Passano da un dispositivo all'altro come `waiting/<account>/<Message-ID>`, accanto a `snooze/…`.

**Eventi trovati nei messaggi** (migrazione 0011): `message_events` (messaggio, elenco in JSON con tipologia, dati e stato di ogni card: nuova, nel calendario, scartata, e se è fatta o pagata; quando si è guardato). Un elenco vuoto vuol dire «guardato, non c'è niente», così non si chiede di nuovo. Segue il messaggio quando si cancella.

**Card su tutti i dispositivi** (migrazione 0012): `message_events` ha anche `key` (impronta di provider, account e `Message-ID`, uguale ovunque), `sure` (l'ha detto l'utente), `device` (chi l'ha letta) e `told` (già condivisa). `waiting_events` tiene ciò che è arrivato per mail non ancora scaricate; `device_pages` le pagine già lette. L'evento creato nel calendario di un dispositivo non viaggia: sull'altro la card risulta proposta.

### 3.12 Dispositivi (migrazione 0008)

```sql
CREATE TABLE device_state (key TEXT PRIMARY KEY, value TEXT NOT NULL) WITHOUT ROWID;
CREATE TABLE device_records (
  key    TEXT PRIMARY KEY,      -- 'settings/appearance.theme', 'signature/<uid>', ...
  value  TEXT,                  -- JSON; NULL = eliminato
  stamp  INTEGER NOT NULL,      -- quando è cambiato (ms)
  device TEXT NOT NULL,         -- dove: decide a parità di data
  local  TEXT,                  -- ciò che c'è qui, come visto l'ultima volta
  todo   INTEGER NOT NULL DEFAULT 0,   -- non ancora applicato qui
  hidden INTEGER NOT NULL DEFAULT 0    -- account tolto da questo dispositivo
) WITHOUT ROWID;
CREATE TABLE device_files (blob_key TEXT PRIMARY KEY, sha TEXT NOT NULL) WITHOUT ROWID;
```

`signatures` e `templates` hanno anche un `uid`, uguale su ogni dispositivo.

## 4. Trigger e invarianti

- Trigger su `message_folders` e `messages.is_read` mantengono `folders.total_count/unread_count`, `threads.unread_count` e `thread_folders`. Durante la sync iniziale i trigger restano attivi ma lo scrittore raggruppa migliaia di righe per transazione; se i benchmark lo mostrano lento, i contatori si ricalcolano a fine batch.
- Un messaggio esiste solo se appartiene ad almeno una cartella; quando l'ultima riga di `message_folders` sparisce, lo scrittore elimina il messaggio (e quindi corpo, allegati, riga FTS) e aggiorna/elimina il thread.
- `pending_ops` con `state IN ('queued','running')` "proteggono" il loro `target_key` dalla sync (vedi [ARCHITECTURE.md](ARCHITECTURE.md#45-motore-di-sincronizzazione)).

## 5. Retention

| Dato | Default | Configurabile |
|---|---|---|
| Corpi dei messaggi | tutti quelli scaricati | sì: "conserva corpi offline per N mesi" |
| Allegati in cache | 2 GB, LRU | sì |
| `avatars` | trovati 7 giorni, non trovati 30 giorni, poi si richiedono di nuovo | svuotabile da Avanzate |
| `audit_log` | 365 giorni | sì (minimo 30) |
| `pending_ops` completate | 7 giorni | no |
| `approvals` | 365 giorni | con l'audit |
