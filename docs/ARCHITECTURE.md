# Flymail — Architettura

> Stato: **approvato (fase 0, 2026-12-20)**. Si aggiorna durante lo sviluppo: le decisioni nuove vanno in ARCHITECTURE.md §8.
> Ultimo aggiornamento: 2026-12-20.

Flymail è un client desktop personale (macOS + Windows) che unifica posta, calendario e contatti di più account, con un server MCP integrato per gli agenti AI. Questo documento descrive i moduli, i flussi di dati e le decisioni prese, con le alternative scartate.

Documenti collegati: [DATA_MODEL.md](DATA_MODEL.md) · [SECURITY.md](SECURITY.md) · [UI_SPEC.md](UI_SPEC.md) · [ROADMAP.md](ROADMAP.md) · [SETUP_GOOGLE.md](SETUP_GOOGLE.md) · [MCP.md](MCP.md)

---

## 1. Principi guida

1. **Local-first.** La UI legge *solo* dal database locale. La rete aggiorna il database in background; le azioni dell'utente modificano subito il database (UI ottimistica) e finiscono in una coda di operazioni che le applica al server con retry. Questo è ciò che rende possibili i budget di prestazioni e l'uso offline.
2. **Un attore per account.** Ogni account ha il suo motore di sync (task `tokio`) isolato: un server lento o rotto (es. legacy) non rallenta gli altri.
3. **Sicuro di default, degradabile per scelta esplicita.** Tutto usa `rustls`; solo gli account con "Modalità compatibilità legacy" attiva usano OpenSSL con impostazioni permissive.
4. **Il contenuto delle email non è fidato.** Né per il renderer (HTML sanitizzato, iframe senza script) né per gli agenti (delimitato come dato nei risultati MCP).
5. **Un solo punto d'accesso ai dati.** UI (via comandi Tauri) e MCP (via tool) passano dagli stessi servizi applicativi in `core`: stesse regole, stessa coda di operazioni, stesso audit.

---

## 2. Vista d'insieme

```mermaid
flowchart LR
  subgraph FE["Frontend (React + TS, WebView)"]
    UI[UI shadcn/ui] --> TQ[TanStack Query]
    UI --> ZS[Zustand: stato UI]
    TQ --> IPC[bindings IPC generati]
  end

  subgraph APP["App Tauri (Rust)"]
    CMD[commands/*] --> SVC
    EVT[eventi verso UI]
    TRAY[tray + kill switch]
    subgraph CORE["crate core: servizi applicativi"]
      SVC[MailService / CalendarService / ContactService]
      OPQ[OpQueue: coda operazioni]
      BUS[EventBus]
      SYNC[SyncSupervisor]
    end
    MCP[crate mcp: server rmcp + permessi + audit]
    MCP --> SVC
  end

  IPC <--> CMD
  BUS --> EVT

  SVC --> STORE[(crate store: SQLite + FTS5, SQLCipher)]
  OPQ --> STORE
  SYNC --> MAIL[crate mail]
  SYNC --> CAL[crate calendar]
  SYNC --> CON[crate contacts]
  OPQ --> MAIL & CAL & CON
  MAIL --> NET[crate net: TCP + TLS]
  NET --> RUSTLS[rustls]
  NET --> LEG[crate tls-legacy: OpenSSL vendored]
  MAIL & CAL & CON --> AUTH[crate auth: OAuth2 + keyring]
  CAL & CON --> HTTP[reqwest + rustls]

  SIDE[binario flymail-mcp: stdio] -- socket locale --> MCP
  AGENT1[Claude Desktop / Code] -- stdio --> SIDE
  AGENT2[agente HTTP] -- HTTP streamable 127.0.0.1 + token --> MCP
```

---

## 3. Struttura del repository

```
flymail/
├── package.json, pnpm-lock.yaml, vite.config.ts, tsconfig.json, components.json
├── src/                          # frontend React
│   ├── app/                      # shell, layout a tre pannelli, routing
│   ├── components/ui/            # componenti shadcn (generati e poi personalizzati)
│   ├── components/               # componenti di prodotto condivisi
│   ├── features/                 # mail/, compose/, calendar/, contacts/, settings/, mcp/
│   ├── lib/                      # ipc (bindings generati), query client, shortcuts, format
│   └── styles/                   # token di design, font locali
├── src-tauri/
│   ├── Cargo.toml                # workspace + crate dell'app
│   ├── tauri.conf.json, capabilities/, icons/
│   ├── src/                      # main.rs, commands/, tray.rs, state.rs, events.rs
│   ├── crates/
│   │   ├── core/                 # tipi di dominio, servizi, OpQueue, EventBus, SyncSupervisor
│   │   ├── store/                # SQLite, migrazioni, repository, FTS5, query di ricerca
│   │   ├── auth/                 # OAuth2 PKCE loopback, refresh, keyring
│   │   ├── net/                  # connessione TCP + TLS (rustls | legacy) + diagnostica
│   │   ├── tls-legacy/           # connettore OpenSSL vendored, TOFU pinning
│   │   ├── mail/                 # provider Gmail API, IMAP, SMTP; MIME; sanitizzazione; threading; classificatore
│   │   ├── calendar/             # Google Calendar API, CalDAV, iCalendar, ricorrenze
│   │   ├── contacts/             # People API, CardDAV, vCard; servizio avatar e miniature
│   │   ├── mcp/                  # server rmcp, catalogo dei tool, permessi, approvazioni, audit
│   │   ├── link/                 # socket locale tra il sidecar e l'app
│   │   ├── trackpad/             # dita sul trackpad (macOS)
│   │   ├── awake/                # tiene sveglio il computer quando risponde al telefono
│   │   └── android/              # ponte verso il codice Kotlin (JNI)
│   ├── gen/android/              # progetto Android: vedi ANDROID.md
│   └── src/bin/flymail-mcp.rs    # sidecar stdio ↔ socket locale
├── tests/
│   ├── docker/                   # docker-compose: Dovecot moderno, Dovecot legacy TLS 1.0,
│   │                             # Dovecot "stile PoliTo" (DHE-1024), Postfix, Radicale
│   └── fixtures/                 # .eml di prova, iCalendar, vCard
├── docs/
└── .github/workflows/            # release.yml (build a ogni nuova versione), ci.yml (controlli completi, avvio manuale)
```

Rispetto alla struttura proposta ho aggiunto il crate **`net`**: incapsula "apri una connessione verso host:porta con questa politica TLS" e restituisce uno stream unico (`Box<dyn AsyncStream>`) più un report di diagnostica. Così `mail` (IMAP e SMTP) non sa se sotto c'è rustls o OpenSSL, e la diagnostica è identica per i due backend.

### Dipendenze tra crate (senza cicli)

```
core ← store
core ← auth
core ← net ← tls-legacy
core ← mail      (usa net, auth, store)
core ← calendar  (usa auth, store)
core ← contacts  (usa auth, store)
core ← mcp       (usa i servizi di core tramite trait)
app  ← tutti
```

`core` definisce i trait (`MailProvider`, `CalendarProvider`, `ContactProvider`, `SecretStore`, `Clock`) e i servizi applicativi; le implementazioni stanno nei crate specifici e vengono collegate nell'app. Questo permette test dei servizi con provider finti.

---

## 4. Moduli

### 4.1 `store` — database locale

- **`rusqlite`** con SQLite *bundled* compilato con **SQLCipher** (`bundled-sqlcipher-vendored-openssl`) e FTS5.
- **Concorrenza**: modalità WAL; **un solo thread scrittore** (attore che riceve comandi su un canale e li esegue in transazioni raggruppate) e un **pool di connessioni in sola lettura** (4 connessioni). Le chiamate da `async` passano da `spawn_blocking` o dal canale dello scrittore. Questo evita `SQLITE_BUSY` e tiene le letture della UI sempre veloci anche durante una sync massiccia.
- **Migrazioni**: file SQL numerati in `crates/store/migrations/`, inclusi nel binario con `include_str!`, applicati da un piccolo runner proprio (versione in `PRAGMA user_version`). Mai modificare una migrazione già rilasciata.
- **Ricerca**: parser degli operatori (`from:`, `to:`, `subject:`, `has:attachment`, `is:unread`, `is:starred`, `in:`, `label:`, `account:`, `before:`, `after:`, `larger:`, frasi tra virgolette, `-negazione`) che produce *una* query SQL: filtri strutturati sulle colonne indicizzate + `MATCH` FTS5 sul testo. Dettagli in [DATA_MODEL.md](DATA_MODEL.md#33-ricerca-full-text).

### 4.2 `auth` — credenziali e OAuth2

- **Segreti** solo nel portachiavi del sistema tramite `keyring` (Keychain su macOS, Credential Manager su Windows). Chiave: `service = "dev.flymail.desktop"`, `user = "<account_id>:<ruolo>"` (es. `12:oauth-refresh`, `12:imap-password`, `db:key`).
- **OAuth2 Google**: scritto sopra `reqwest` (nessun crate `oauth2`), flusso *Authorization Code + PKCE (S256)*, redirect su `http://127.0.0.1:<porta casuale>/callback` con un micro-server HTTP che accetta **una** richiesta, verifica `state` e si chiude. Il browser di sistema si apre con `tauri-plugin-opener`.
- **Refresh**: `TokenManager` per account tiene l'access token in memoria con la scadenza; lo rinnova 2 minuti prima o su `401`, con un mutex per evitare refresh concorrenti. Su `invalid_grant` l'account passa allo stato `auth_required` e la UI mostra un banner con la spiegazione (vedi [SETUP_GOOGLE.md](SETUP_GOOGLE.md#errore-invalid_grant)).
- **Client ID/secret Google**: inseriti dall'utente nella procedura guidata (provengono dal *suo* progetto Cloud). Per le app desktop Google considera il secret non confidenziale, ma lo salviamo comunque nel portachiavi.

### 4.3 `net` e `tls-legacy` — trasporto

```rust
// core: configurazione salvata per ogni server
pub struct ServerConfig { host, port, security, username, auth, legacy: Option<LegacyTls> }
pub enum Security { Implicit, Starttls, Plain /* solo verso questo computer, per i test */ }

// net: `legacy = None` → rustls, `Some` → OpenSSL. Nessun ripiego automatico fra i due.
pub async fn connect(&ServerConfig, Protocol, pin) -> Result<Connection { stream, report, greeted }>;
pub async fn probe(&ServerConfig, Protocol) -> Result<ProbeResult>;   // mai credenziali
```

- **Moderno**: `tokio-rustls` + `rustls-platform-verifier` (usa il trust store del sistema, quindi anche CA aggiunte dall'utente). TLS 1.2 e 1.3, solo cifrari AEAD con ECDHE.
- **Legacy**: `openssl` (feature `vendored`, quindi stessa versione, 4.1, su Mac e Windows, indipendente dal sistema) + `tokio-openssl`. Opzioni per account: versione minima/massima, `SECLEVEL`, lista cifrari, verifica del certificato `strict | tofu | none`. Dettagli e rischi in [SECURITY.md](SECURITY.md#3-modalità-compatibilità-legacy).
- **STARTTLS** è gestito in `net` per IMAP (`a STARTTLS`) e SMTP (`EHLO` → `STARTTLS` → `EHLO`) prima dell'handshake, così entrambi i backend TLS lo supportano.
- **`TlsReport`** (diagnostica): protocollo negoziato, cifrario, scambio di chiavi e dimensione (es. "DH 1024 bit"), catena dei certificati con impronte SHA-256, esito della verifica, libreria usata. Il pannello "Diagnostica connessione" esegue anche una **sonda** che prova TLS 1.3 → 1.0 e diversi `SECLEVEL` e suggerisce la configurazione minima che funziona.

### 4.4 `mail` — provider di posta

| Account | Lettura | Invio | Push/aggiornamenti |
|---|---|---|---|
| Gmail | **Gmail API** (REST) | Gmail API `messages.send` | polling `history.list` (60 s in primo piano, 5 min in background) + IMAP IDLE opzionale come "campanello" |
| iCloud | IMAP `imap.mail.me.com:993` | SMTP `smtp.mail.me.com:587` STARTTLS | IMAP IDLE su INBOX |
| IMAP generico | IMAP | SMTP | IDLE se offerto, altrimenti polling |
| Legacy | IMAP su OpenSSL | SMTP su OpenSSL (o moderno, scelto per ruolo) | come sopra |

**Componenti:**

- **IMAP di Gmail** (storico completo, `mail/src/gmail/bulk.rs`): un client minimo nostro, vedi §8.
- **IMAP generico** (`mail/src/imap/`): lo stesso client usato per lo storico di Gmail, esteso con `LIST` SPECIAL-USE, `STORE`, `MOVE`/`COPYUID`, `APPEND`, `CREATE`, `IDLE`, `CONDSTORE` e i meccanismi PLAIN, LOGIN e CRAM-MD5. Funziona anche con server senza estensioni.
- **SMTP** (`mail/src/smtp.rs`): client nostro, sullo stesso stream moderno o legacy. Se la connessione cade dopo il punto finale l'esito è incerto: si cerca il messaggio in Inviati e **non si reinvia mai da soli**.
- **`Provider`** (`mail/src/provider.rs`): Gmail e IMAP dietro la stessa interfaccia (sync, storico, coda, testi, allegati, bozze); il supervisore e i comandi non distinguono il protocollo.
- **MIME**: `mail-parser` per leggere (gestisce bene charset vecchi e MIME malformato), `mail-builder` per costruire (multipart/alternative HTML + testo, allegati, inline `cid:`, header `In-Reply-To`/`References`).
- **Sanitizzazione HTML**: `ammonia` con allowlist stretta (vedi [SECURITY.md](SECURITY.md#4-rendering-sicuro-delle-email)), più una passata che riscrive le immagini remote in segnaposto e rimuove i pixel di tracciamento noti.
- **Threading**: Gmail fornisce `threadId`. Per IMAP: `Message-ID` / `In-Reply-To` / `References` in `thread_refs`; le conversazioni si uniscono in qualunque ordine arrivino i messaggi. L'oggetto da solo non basta mai a unirli.
- **Autodiscovery** (`mail/src/discover.rs`): 1) iCloud, noto; 2) `autoconfig.<dominio>`, `/.well-known/autoconfig` e il database di Thunderbird, solo via HTTPS; 3) record MX (Google, iCloud, o il gestore cercato nel database); 4) SRV RFC 6186; 5) i nomi usuali (`imap.`, `mail.`, `smtp.`) provati davvero. Esce **solo il dominio**, mai l'indirizzo. I server trovati si mostrano prima di chiedere la password, poi **test di connessione reale** a entrambi prima di salvare.

**Server dei gestori usati** (trovati da soli dall'indirizzo; verificati con prove reali il 2026-12-20 e il 2026-12-24, vedi [SECURITY.md](SECURITY.md#32-prove-reali-sui-server)):

| Profilo | IMAP | SMTP | TLS | Note |
|---|---|---|---|---|
| iCloud | `imap.mail.me.com:993` SSL | `smtp.mail.me.com:587` STARTTLS | moderno | password per app |
| TimMail | `imap.tim.it:143` STARTTLS | `smtp.tim.it:587` STARTTLS | **moderno** (TLS 1.2 ECDHE, cert valido) | 993/465 chiusi; IMAP solo `AUTH=PLAIN`, niente IDLE/CONDSTORE → polling |
| PoliTo studenti | `imap.studenti.polito.it:993` SSL | `smtp.studenti.polito.it:465` SSL | IMAP **legacy** (solo DHE-RSA con DH 1024 bit), SMTP moderno | rustls non supporta DHE: serve OpenSSL con `SECLEVEL=1` |

### 4.5 Motore di sincronizzazione

Ogni account ha un `AccountActor` (task `tokio`) con questa macchina a stati:

```
Idle → Connecting → InitialSync → Incremental ⇄ Waiting(IDLE | timer) → …
                  ↘ AuthRequired (invalid_grant, password errata)
                  ↘ Backoff(errore di rete: 2s, 4s, … max 5 min, con jitter)
```

**Gmail (API):**
1. *Avvio*: `getProfile` (si salva subito lo `historyId`), etichette con i conteggi. Da qui in poi le novità arrivano dal passo 2, tutto il resto dal passo 3.
2. *Incrementale* (ogni 60 s): `history.list(startHistoryId)` → applica `messagesAdded/Deleted`, `labelsAdded/Removed`. Se Google risponde `404` (historyId troppo vecchio) si riparte dal passo 1, si tolgono i messaggi spariti e si rileggono le etichette degli altri.
3. *Storico* (`gmail/bulk.rs`): **tutta la casella**, dal messaggio più recente al più vecchio, via **IMAP** di Gmail (`XOAUTH2`, stesso token e stesso ambito). Due passate: prima intestazioni, etichette, struttura e anteprima di tutti i messaggi (lotti da 250), poi i testi per leggere e cercare offline (gli allegati si scaricano quando servono). Il punto raggiunto si salva dopo ogni lotto. Se IMAP non è raggiungibile la prima passata usa le API, più lentamente.
4. *Corpi*: quelli non ancora scaricati arrivano alla prima apertura (`format=full`).

**Quota delle API Gmail**: 6.000 unità al minuto per utente; `messages.get` costa 20 unità con `metadata` e 60 con `full` ([documentazione](https://developers.google.com/workspace/gmail/api/reference/quota)). `gmail/quota.rs` distribuisce le richieste entro il limite, lascia passare per prime quelle che l'utente sta aspettando e ferma tutto l'account per qualche secondo quando Google risponde con un errore di quota (429, oppure 403 con vari motivi).

**Errori mostrati**: una sync fallita si ritenta da sola; l'avviso compare dopo 3 tentativi falliti di fila, mai per i limiti di frequenza né per le interruzioni dello storico.

**IMAP** (`imap/sync.rs`):
1. `LIST` con `SPECIAL-USE` (o i nomi più comuni in italiano e inglese) assegna i ruoli. Una cartella con un ruolo che sul server manca (di solito Archivio) si crea quando serve.
2. **Un messaggio, una riga**: l'identità è un'impronta di `Message-ID`, data, mittente e oggetto. `imap_copies` dice dove sono le sue copie sul server, `message_folders` quello che si vede, cioè le copie più le modifiche ancora in coda. Uno spostamento fatto altrove o un cambio di `UIDVALIDITY` quindi non creano duplicati.
3. A ogni giro: Posta in arrivo, Bozze e Inviati; le altre cartelle ogni minuto. `STATUS` dice se è cambiato qualcosa. I nuovi arrivano da `UIDNEXT`; i flag con **CONDSTORE** (`CHANGEDSINCE`) oppure, senza, confrontando gli ultimi 500 messaggi a ogni giro e tutti ogni 15 minuti; le eliminazioni si cercano solo se il conteggio non torna.
4. *Storico*: tutta la posta di tutte le cartelle, dal messaggio più recente, prima intestazioni e poi testi, riprendendo da dove era rimasto.
5. **IDLE** sulla Posta in arrivo; senza, un controllo ogni 20 s con la finestra attiva e ogni 60 s altrimenti. Al massimo 3 connessioni per account (sync, storico, coda e aperture).
6. *Azioni*: un messaggio sta in una cartella, quindi etichettare significa spostare. L'operazione annota tutte le cartelle lasciate e l'annullamento lo riporta esattamente lì. Le modifiche uguali si inviano insieme; quelle rifiutate dal server tornano indietro da sole.
7. *Bozze*: ogni salvataggio carica una copia nuova ed elimina la precedente (IMAP non sa modificare un messaggio). *Inviati*: la copia si aggiunge solo se il server non l'ha già messa.

**Coda delle operazioni (OpQueue)**: tabella `pending_ops`. Un'azione (archivia, sposta, flag, invia, crea evento…) fa in **una transazione**: aggiornamento ottimistico del DB + inserimento dell'operazione. Un worker per account le esegue in ordine (per oggetto), con retry esponenziale; gli errori permanenti (es. messaggio sparito) annullano la modifica locale e notificano la UI.

**Conflitti**: il server è la fonte di verità, *tranne* per gli oggetti con operazioni locali ancora in coda: la sync li salta finché l'operazione non è confermata, poi rilegge lo stato dal server. Per eventi e contatti si usa `ETag`/`If-Match`: su `412 Precondition Failed` si rilegge la versione remota e si riapplicano solo i campi modificati localmente (merge a livello di campo); se lo stesso campo è cambiato su entrambi i lati vince il server e l'utente vede un avviso.

**Invio**: la bozza diventa un'operazione `send` con `not_before = ora + ritardo annullamento` (default 10 s, configurabile 0–60 s). "Annulla invio" cancella l'operazione prima della scadenza. L'**invio programmato** usa lo stesso meccanismo con una data futura (limite: l'app deve essere aperta o nella tray in quel momento; documentato nei limiti noti).

### 4.6 `calendar` e `contacts`

- **Google**: Calendar API (`events.list` con `syncToken` per l'incrementale, `events.insert/patch/delete`, `sendUpdates=all` per gli inviti) e People API (`people.connections.list` con `syncToken`, più `otherContacts` per l'autocompletamento).
- **iCloud / CalDAV / CardDAV** (`net::dav`): `reqwest` + `quick-xml`; discovery via `/.well-known/…` → `current-user-principal` → `…-home-set`; sync incrementale con `sync-collection` (RFC 6578) e ripiego su `getctag` + `ETag`. Le credenziali vanno solo a `https` (o a questo computer) e solo allo stesso dominio dell'indirizzo di partenza.
- **Formati**: un solo parser nostro per iCalendar e vCard (`core::vobject`), che conserva ciò che non capisce: si modifica il file originale e si rimanda al server intero. Ricorrenze espanse in lettura con `rrule` per la finestra visibile; fusi orari con `chrono-tz`. Gli eventi si salvano in UTC + fuso originale; quelli di un'intera giornata sono date, da mezzanotte a mezzanotte UTC.
- **Modifiche** (`calendar::edit`, `contacts::edit`): si applicano al database e si accodano in `pim_ops` nella stessa transazione, quindi funzionano anche senza rete. La versione del server non sostituisce quella locale finché resta qualcosa da mandare. Se il server ha cambiato lo stesso oggetto si riparte dalla sua versione e si riapplicano solo i campi toccati dall'utente; se rifiuta, la modifica torna indietro con un avviso.
- **Sincronizzazione** (`src/pim.rs`): all'avvio, al ritorno sulla finestra e subito dopo una modifica; i calendari ogni minuto con la finestra in uso (ogni 5 altrimenti), i contatti ogni 10 minuti.
- **Inviti**: le email con parte `text/calendar` (iMIP) mostrano una scheda con *Sì / Forse / No*. Per Google e iCloud la risposta passa dal calendario; altrimenti parte un `METHOD:REPLY` via SMTP. Risposta e copia dell'evento restano in `invites`.

### 4.7 Classificatore Smart Inbox

Divide la posta in arrivo in **Persone, Comunicazioni, Notifiche, Newsletter** (vedi [UI_SPEC.md §4.2](UI_SPEC.md#42-smart-inbox-categorie)). Gira **in locale**, nel crate `mail` (modulo `classify`), quando lo scrittore salva un messaggio: nessun servizio esterno, nessun modello da addestrare, e ogni decisione si può spiegare ("Perché è qui?" nel menu del messaggio).

Ordine di valutazione, ci si ferma alla prima risposta:

1. **Scelta manuale** dell'utente sul messaggio (`category_source = 'user'`).
2. **Lezioni su un oggetto simile** (`lessons`): l'utente ha corretto un messaggio dello stesso mittente con almeno metà delle parole dell'oggetto in comune (senza numeri, codici e parole vuote).
3. **Regole** dell'utente (`category_rules`): mittente esatto, poi dominio, poi `List-Id`.
4. **Lezioni sul mittente**: per gli altri oggetti vale ciò che dice la maggioranza delle correzioni fatte su messaggi che il classificatore giudicava allo stesso modo. Se si contraddicono decide il classificatore.
5. **Categorie del provider** (solo Gmail): `CATEGORY_PERSONAL` → Persone, `CATEGORY_FORUMS` → Comunicazioni, `CATEGORY_UPDATES` e `CATEGORY_SOCIAL` → Notifiche, `CATEGORY_PROMOTIONS` → Newsletter.
6. **Euristiche** con punteggio, in quest'ordine di forza:
   - *Persone*: il mittente è in rubrica o gli hai scritto (`known_addresses.sent_count > 0`), oppure il messaggio risponde a uno tuo (`In-Reply-To` di un messaggio inviato); e non ci sono segnali di invio automatico.
   - *Newsletter*: `List-Unsubscribe` presente insieme a segnali di invio massivo (`Precedence: bulk`, `Feedback-ID`/intestazioni delle piattaforme di invio, mittente non personale) senza `List-Post` (non è una lista di discussione).
   - *Comunicazioni*: lista di discussione o istituzionale (`List-Id` con `List-Post`), oppure messaggio a molti destinatari (≥ 5 o destinatari nascosti) da un'organizzazione, in particolare dal **dominio dell'account** (es. avvisi di `polito.it` sulla casella studenti).
   - *Notifiche*: `Auto-Submitted: auto-generated`, mittenti `noreply`/`no-reply`/`notifications`/`alerts`, parole tipiche nell'oggetto (ordine, spedizione, codice, verifica, ricevuta, accesso, password) senza `List-Unsubscribe` di tipo marketing.
   - Nessun segnale → *Persone* (meglio una newsletter tra le persone che una persona persa tra le newsletter).

La classificazione usa solo intestazioni e metadati, quindi funziona anche prima di scaricare il corpo. Test: un corpus di `.eml` di esempio etichettati a mano in `tests/fixtures/classify/`, con un'accuratezza minima verificata in CI. 
**Imparare dalle correzioni** (`store::lessons`): «Questo e i prossimi simili», la scelta predefinita quando si cambia categoria, salva una lezione; «Solo questo messaggio» no. Le lezioni sono righe leggibili, che si vedono e si cancellano in *Impostazioni → Posta in arrivo*. Insegna solo l'utente: ciò che fanno gli agenti non lascia lezioni.

**Spam**: *Segnala come spam* e *Non è spam* valgono anche per i messaggi successivi dello stesso indirizzo, che appena arrivano vengono spostati (`lessons::settle`, con la normale coda di operazioni). Due limiti voluti: chi ha ricevuto messaggi dall'utente non finisce mai nello spam da solo, e dallo spam si esce solo se `Authentication-Results` del server che ha ricevuto il messaggio conferma il dominio del mittente (DMARC, o DKIM allineato), altrimenti basterebbe falsificare un indirizzo fidato. Annullare l'azione cancella la lezione. Su Gmail impara anche Google, perché l'etichetta Spam cambia sul server.

**Annullare un cambio di categoria**: prima di cambiare, `store::category_before` fotografa categorie, regole e lezioni toccate; `undo_category` le rimette com'erano. Le ultime 20 fotografie stanno solo in memoria: dopo un riavvio non c'è più un messaggio con *Annulla* che le chieda.

**Risposta mancante** (`store::snooze`): «Avvisami se non rispondono» è un promemoria (`snoozes.waiting_reply`) che non nasconde la conversazione. La richiesta parte con la bozza e aspetta in `follow_ups` finché il messaggio inviato non compare fra quelli sincronizzati, perché solo allora si sa a quale conversazione appartiene. La toglie una risposta vera, non una automatica (`is_automated`), oppure cestinare la conversazione; archiviarla no. Alla scadenza torna nella posta in arrivo come un «Ricorda dopo».

**Disiscrizione** (`mail::unsubscribe`): dalle intestazioni si sceglie il modo più semplice fra una richiesta diretta (RFC 8058), un messaggio all'indirizzo della lista e la pagina del mittente nel browser. Le regole di sicurezza sono in [SECURITY.md](SECURITY.md#42-richieste-verso-indirizzi-scelti-dal-mittente), §4.2.

### 4.8 Avatar

Servizio `AvatarService` nel crate `contacts` (dove vivono le foto dei contatti). Il download sta in `contacts::avatar` (`AvatarFetcher`), la cache e la coda in `src/avatars.rs`. Il frontend chiede gli avatar **solo per le righe visibili**; il backend li cerca con deduplica e al massimo 4 richieste in parallelo. Se un servizio non risponde si riprova dopo 10 minuti, senza segnare l'immagine come mancante. Per i mittenti che compaiono **solo in spam o cestino** non parte nessuna richiesta.

| Ordine | Fonte | Come |
|---|---|---|
| 1 | Rubrica | foto dei contatti Google/iCloud già sincronizzate (`contacts.photo`) |
| 2 | Gravatar | `https://gravatar.com/avatar/<sha256(email)>?s=96&d=404` |
| 3 | Libravatar | record SRV `_avatars-sec._tcp.<dominio>` se esiste (server federato), altrimenti `seccdn.libravatar.org`, stesso schema di hash |
| 4 | Logo BIMI | record TXT `default._bimi.<dominio>` → SVG del logo, rasterizzato con `resvg` (renderer SVG in Rust senza script né risorse esterne) |
| 5 | Icona del sito | `https://<dominio>/apple-touch-icon.png`, poi `/favicon.ico`, anche su `www.`, poi i `<link rel="icon">` della pagina iniziale; **solo per i mittenti automatici** e mai per i domini di posta personale (gmail.com, icloud.com, tim.it, studenti.polito.it…), dove il logo sarebbe quello del provider e non della persona |
| 6 | Iniziali | generate nel frontend, nessuna rete |

Per le fonti 4 e 5 il dominio è quello **registrabile** (Public Suffix List): `mail.amazon.it` diventa `amazon.it`. Un sottodominio potrebbe essere unico per ogni destinatario e fare da tracciatore. La fonte 1 arriva con i contatti (fase 5).

Le immagini vengono decodificate dal crate `image` (sicuro sulla memoria anche con file malformati), ridimensionate a 96×96, ricodificate in WebP senza metadati e salvate in `avatars`. Al frontend arrivano tramite il protocollo interno `flymail-avatar://`, quindi il WebView non contatta mai siti esterni. Lo stesso modulo genera le **miniature degli allegati immagine** (JPEG, PNG, GIF, WebP; HEIC mostra solo l'icona, limite noto).

### 4.9 Dispositivi uguali

Preferenze, firme, modelli, «Ricorda dopo», avvisi di mancata risposta, regole delle categorie, lezioni, **card delle mail** e aspetto degli account sono uguali su ogni dispositivo dell'utente, senza un nostro server: passano da una cartella (**«Flymail Sync»**; in Gmail un'etichetta nascosta) di un account scelto da lui. Il provider vede solo dati cifrati ([SECURITY.md](SECURITY.md#2-gestione-dei-segreti), §2.3).

- **`store::devices`**: ogni cosa condivisa è una riga con chiave, valore JSON, data e dispositivo (`device_records`). Per trovare le modifiche locali si confronta ciò che c'è con ciò che si era visto l'ultima volta, quindi nessun altro punto dell'app deve ricordarsi di segnalarle. Vince la modifica più recente, una chiave alla volta; a parità di data decide l'id del dispositivo.
- **`mail::devices`**: ogni dispositivo tiene nella cartella **un solo messaggio**, con tutto ciò che sa, e legge quelli degli altri. Nessuno scrive ciò che è di un altro, quindi non servono blocchi. I file dei modelli hanno messaggi propri, riconosciuti dall'impronta.
- **Card** (`store::found`, `Kind::Found`): sono troppe per stare nel messaggio di stato, quindi viaggiano in pagine da 1.500 mail l'una, riunite in una sola quando superano le 30. Una mail si riconosce da provider, account e `Message-ID`, perché gli id locali sono diversi ovunque. Vince ciò che ha detto l'utente su ciò che ha detto il modello, poi il più recente. Ciò che arriva prima della sua mail aspetta in `waiting_events`. Una correzione o una mail recente parte subito; il resto si raccoglie e parte ogni 5 minuti.
- **Domande all'AI** (`mail::devices::relay`, `Kind::Ask` e `Kind::Answer`): vedi §4.11, *Ponte*. Passano dalla stessa cartella, si cancellano appena lette e in ogni caso dopo 15 minuti.
- **`src/devices.rs`**: quando scambiare (dopo una modifica, al ritorno in primo piano, ogni tanto) e che cosa aggiornare nell'interfaccia.
- **Mai condivisi**: password, token, bozze e copie dei messaggi (sono già sul server; una domanda all'AI ne porta il testo per il tempo che serve), invii programmati, agenti, impostazioni che valgono solo per un computer. Degli account passano nome, colore e server: sull'altro dispositivo resta da fare l'accesso.
- **Codice QR** (`src/commands/pairing.rs`): dà al telefono in un colpo solo ciò che non può sapere. Si conferma dopo l'accesso all'account.

### 4.10 `mcp` — server per agenti

Riassunto (dettagli in [MCP.md](MCP.md) e [SECURITY.md](SECURITY.md#5-server-mcp)):

- **`flymail-mcp-server`** (`crates/mcp`, su `rmcp`) contiene il catalogo dei tool e tutto ciò che vale per ogni chiamata; non sa che cosa fanno. L'app gli risponde con un **piano** (`src/agents/`): di quali permessi ha bisogno, quanti oggetti tocca, se è sensibile, che cosa mostrare all'utente e la funzione che lo esegue. Il piano si prepara senza cambiare nulla, così si può rifiutare o far approvare prima.
- **Ogni chiamata**: token → profilo → argomenti ammessi → piano → permessi (livello × account × categoria) → [approvazione] → esecuzione con gli stessi servizi e la stessa coda dell'interfaccia → registro → risposta con il contenuto di terzi delimitato. Il profilo si rilegge ogni volta: permessi, sospensione e revoca valgono subito, anche a sessione aperta.
- **HTTP streamable** (`rmcp` + `axum`), senza sessione, su `127.0.0.1:<porta>` (47833, configurabile): `Authorization: Bearer`, `Host` ammesso, nessun `Origin`.
- **stdio**: `flymail-mcp` è un *tubo* tra il client e l'app attraverso un **Unix domain socket** (`0600`) o una **named pipe** (`crates/link`); la prima riga è il token. Se l'app è chiusa la avvia con `--background` (nessuna finestra) e attende fino a 10 s.
- **Tray**: *Apri Flymail · Interrompi tutti gli agenti · Esci da Flymail*. Con *Resta attiva quando chiudi la finestra* l'app continua lì; di norma chiudere la finestra la chiude.

### 4.11 Aiuto dell'AI

`src-tauri/src/ai/` prepara le richieste e sceglie il motore; `src/features/ai/` ha i riquadri e il pannello dei comandi. Regole di sicurezza in [SECURITY.md §5.7](SECURITY.md#57-aiuto-dellai) e [§5.8](SECURITY.md#58-comandi-allai).

- **Computer** (`claude.rs`): avvia `claude -p` con l'installazione e l'accesso dell'utente. Modello e impegno li sceglie l'utente; in *Automatico* Haiku per i riassunti e la ricerca, Sonnet per scrivere, per i comandi e per leggere le mail (nelle prove Haiku sbagliava più tipologie). La risposta si legge in tutte le forme in cui la dà (oggetto, elenco di eventi con `verbose` attivo, righe) e un'opzione che la versione installata non conosce si toglie e si riprova. Se manca, non è collegato o non risponde, il riquadro dice che cosa è successo; *Prova il collegamento* nelle impostazioni lo verifica da capo a fondo.
- **Android** (`nano.rs`, `Ai.kt`): Gemini Nano con la Prompt API di ML Kit. Se il modello è da scaricare lo si chiede all'utente. Un testo troppo lungo perde la parte centrale. Dove il telefono ne offre più d'una si sceglie la variante (stabile o anteprima, completa o veloce). Funziona solo con l'app in primo piano.
- **Comandi** (`assistant.rs`): sul computer Claude Code riceve gli strumenti del server MCP di Flymail (§4.10) attraverso `flymail-mcp` e un token che vale solo per quel comando (`Engine::invite`); sul telefono, e dove il programma manca, il modello chiede uno strumento alla volta in JSON e Flymail gli rimanda il risultato. In entrambi i casi è `Session` a decidere se una modifica parte o aspetta l'utente. L'evento `assistant` racconta ogni passaggio (strumento, argomenti accorciati, esito) e il pannello li mostra in sequenza. Un link di Google Meet non esiste finché l'evento non è creato: nel testo sta un segnaposto, sostituito prima dell'invio, e senza link il messaggio non parte.
- **Eventi nelle mail** (`events.rs`, `finder.rs`): un controllo locale sulle parole dice se vale la pena cercare; poi il modello risponde in JSON, con il testo e, sul computer, i PDF fino a 3 MB. Date impossibili o fuori periodo si scartano. L'esito resta in `message_events`. La tipologia si corregge a mano (`change_found_kind`) e le correzioni entrano come esempi nelle domande successive. Se l'utente vuole che lo faccia da sola, `finder::run` guarda ogni messaggio appena arriva, prima che qualcuno lo apra: al massimo 80 domande al giorno, una alla volta, con una pausa se il modello non risponde. Sul telefono solo con l'app in primo piano, come vuole Gemini Nano.
- **Tutta la posta, una volta** (`finder::older`): dalle mail più recenti alle più vecchie, archivio compreso, finché non resta niente da leggere; poi solo quelle nuove. Il controllo sulle parole scarta gratis ciò che non può contenere niente; le altre vanno al modello a gruppi di 8. *Con calma* (predefinita) fa una domanda ogni 2 minuti e al massimo 200 al giorno; *Più in fretta* va di seguito; *In pausa* si ferma. Al limite del piano di Claude aspetta 30 minuti e riprende da dove era. Legge **un solo computer** (il record `reader`): gli altri dispositivi ricevono le card già pronte, e sulle mail nuove gli lasciano 5 minuti di vantaggio.
- **Ponte dal telefono al computer** (`relay.rs`): con `ai.relay` acceso su entrambi, il telefono lascia la domanda cifrata nella cartella dei dispositivi, un computer con Flymail aperta la prende, la passa a Claude Code e lascia la risposta. Il computer guarda ogni 5 secondi (2 se è in uso), fino a 3 domande insieme. Con più computer parte da quello che ha risposto per ultimo e dopo 12 secondi prova il successivo. Se nessuno la prende (25 secondi per l'ultimo) il telefono lo dice e, se può, usa Gemini Nano per il minuto seguente. Il computer dichiara di essere pronto con il record `helper/<dispositivo>`. Finché l'opzione è accesa resta aperto anche a finestra chiusa e, collegato alla corrente, non va in stop da solo (`crates/awake`); lo schermo si spegne come sempre.
- **Ricerca** (`search.rs`): il modello riscrive il desiderio dell'utente come una ricerca del §3.3 di [DATA_MODEL.md](DATA_MODEL.md#33-ricerca-full-text); se non trova niente la si allarga una volta sola.
- **Traduzione, risposte pronte, punto della giornata** (`day.rs`, `mod.rs`): domande e risposte di solo testo.
- **MCP e riassunti**: per riassumere e scrivere MCP non serve, perché è Flymail a chiedere; serve ai comandi, dove il modello deve poter cercare e agire.

### 4.12 App Tauri e frontend

- **IPC**: comandi Tauri tipizzati. Ognuno va in tre posti (`collect_commands!`, `build.rs`, `capabilities/default.json`): se ne manca uno Tauri rifiuta la chiamata, e un test lo controlla; i tipi TypeScript vengono **generati** dai tipi Rust con `tauri-specta` (fallback: `ts-rs`), così frontend e backend non divergono. Eventi backend → UI (`mail-changed`, `agent-activity`, `agent-approvals`, `agents-changed`, …) via `tauri::Emitter`.
- **Stato frontend**: **TanStack Query** per i dati dal backend (cache, invalidazione su evento `mail:changed`), **Zustand** per lo stato puramente UI (selezione, pannelli, composizioni aperte). Liste con **TanStack Virtual**.
- **Paginazione a keyset** (non `OFFSET`): la lista chiede "50 thread prima di (data, id)"; lo scroll virtuale carica le pagine in anticipo.
- **Plugin Tauri**: `opener` (solo `http/https/mailto`), `notification`, `autostart`, `single-instance`, `window-state`, `updater` (anticipato a prima della fase 2, vedi D20). Nient'altro.
- **UI**: shadcn/ui su Tailwind v4, icone `lucide-react`, animazioni Motion; font Inter, Geist e Geist Mono inclusi tramite i pacchetti `@fontsource-variable/*` (nessun CDN). Layout a isole descritto in [UI_SPEC.md](UI_SPEC.md).
- **Tema**: "Sistema" segue `prefers-color-scheme` e il cambio del tema di sistema in tempo reale (evento `matchMedia` + evento Tauri `theme-changed` per la barra del titolo).
- **Swipe** (`SwipeableRow`): su trackpad si leggono gli eventi `wheel` orizzontali (`deltaX`), con blocco della direzione all'inizio del gesto e fine gesto riconosciuta dopo ~120 ms senza eventi (i browser non espongono le fasi del gesto); su touch screen e mouse si usano i `pointer events`. L'azione si decide al rilascio in base alla distanza percorsa. Da verificare in fase 3: che WebView2 su Windows non interpreti lo scorrimento orizzontale come "indietro/avanti" (si disattiva la navigazione a gesti del WebView).
- **Composizione**: popup *dentro* la finestra principale (un'isola fluttuante gestita da Zustand, più bozze contemporanee), non una finestra di sistema separata. Editor **Tiptap**.

---

## 5. Flussi principali

### 5.1 Apertura di una cartella

```
UI: useThreads(folderId) ──IPC──> commands::list_threads
  └─> store (connessione di lettura): SELECT … WHERE folder … ORDER BY last_date DESC, id DESC LIMIT 50
<── 50 righe (≈ 2–5 ms)       Nessuna rete coinvolta.
In parallelo: SyncSupervisor.bump(folder) → priorità alta per quella cartella.
```

### 5.2 Archiviare 20 thread

```
UI (tasto E) ──> commands::archive(thread_ids)
  └─> MailService.archive: transazione { aggiorna message_folders; INSERT pending_ops(kind=archive) }
  └─> EventBus: mail:changed → TanStack Query invalida → lista aggiornata (< 16 ms percepiti)
  └─> OpWorker(account): Gmail `messages.batchModify(removeLabelIds=[INBOX])` | IMAP `UID MOVE`
        ok → segna op completata; errore temporaneo → retry; permanente → rollback + toast
```

### 5.3 Un agente cerca, risponde e cestina (livello "con conferma")

```
Claude ──stdio──> flymail-mcp ──socket──> mcp: search_mail  → permesso lettura ok → risultati (audit: ok)
                                          mcp: reply(send=true) → sensibile → Approval pendente
                                               UI: notifica + finestra "Claude vuole inviare…" [Approva] [Rifiuta]
                                               approvato → MailService.reply → OpQueue(send, ritardo 10 s) (audit: approved)
                                          mcp: trash → sensibile → approvazione → cestino (ripristinabile) (audit)
```

---

## 6. Prestazioni: budget e misura

| Metrica | Budget | Come si misura |
|---|---|---|
| Avvio a finestra visibile | < 400 ms | `tracing` span da `main` al primo `ready` del frontend |
| Avvio a lista interattiva (da cache) | < 800 ms | performance mark nel frontend |
| Apertura cartella da cache (prime 50 righe) | < 100 ms p95 (obiettivo 30) | benchmark `criterion` su DB sintetico + mark frontend |
| Ricerca FTS su 100k messaggi | < 50 ms p95 | benchmark `criterion` con generatore di 100k messaggi realistici |
| Apertura messaggio in cache (sanitizzazione inclusa) | < 50 ms | benchmark + mark |
| Feedback azione (archivia/flag) | < 16 ms | mark frontend |
| Scroll lista 50k thread | 60 fps, nessun frame > 32 ms | Performance panel / script Playwright |
| Memoria a riposo | < 250 MB (processo + WebView) | misura manuale in fase 7 |

Il dataset sintetico è in `crates/store/src/synthetic.rs` (feature `synthetic`: si accende a mano solo per le misure, mai nelle release). Risultati in [perf/REPORT.md](perf/REPORT.md) per l'app intera e in [perf/fase-2-store.md](perf/fase-2-store.md) per il solo database. I benchmark si eseguono a mano a fine fase: sui runner condivisi della CI i tempi oscillano troppo per bloccare una modifica.

---

## 7. Decisioni e alternative scartate

| # | Decisione | Alternative scartate e perché |
|---|---|---|
| D1 | **Tauri 2** | Electron: 5–10× memoria e dimensione; il backend Rust è comunque necessario per sync e MCP. |
| D2 | **Gmail API** invece di IMAP+XOAUTH2 per Gmail | IMAP su Gmail espone le etichette come cartelle (duplicati, `[Gmail]/Tutti i messaggi`), niente thread nativi, sync incrementale meno efficiente. L'API dà `threadId`, etichette native, `historyId` e batch. Costo: un secondo provider di posta da mantenere, quote API (ampiamente sufficienti per uso personale). |
| D3 | **rusqlite** invece di `sqlx` | `sqlx` è async ma aggiunge overhead per query brevi, rende più complicati SQLCipher, FTS5 e i `PRAGMA` per connessione; con un DB locale le query sono di microsecondi, quindi thread dedicati sono più semplici e più veloci. |
| D4 | **SQLCipher sempre attivo**, chiave casuale 256 bit nel portachiavi | DB in chiaro: proteggerebbe solo FileVault/BitLocker, ma copie, backup e sync cloud della cartella esporrebbero tutta la posta. Costo stimato 5–15% sulle letture, da verificare con i benchmark. OpenSSL vendored serve già per la modalità legacy, quindi il costo di build è nullo. |
| D5 | **async-imap** | `imap-next`/`imap-codec`: più rigorosi e completi sulle estensioni, ma API più giovani e meno provate su server strani; li rivaluto se QRESYNC diventa scomodo. `imap` (sync): bloccante. |
| D6 | **OpenSSL vendored** per il legacy | `native-tls`: usa SecureTransport/SChannel, che su macOS e Windows recenti **disabilitano TLS 1.0/1.1 a livello di sistema** e non accettano DH piccoli: non risolverebbe il problema. BoringSSL: ha rimosso proprio i cifrari vecchi. OpenSSL di sistema: assente su Windows e diverso tra macchine. |
| D7 | **rustls + platform-verifier** per tutto il resto | `webpki-roots` (CA incorporate): ignora le CA installate dall'utente e va aggiornato a mano. |
| D8 | **mail-send / SMTP proprio** invece di `lettre` per il trasporto | Vedi 4.4: serve un client generico sullo stream TLS. |
| D9 | **TanStack Query + Zustand** | Redux: troppo cerimoniale; solo Zustand: dovremmo reimplementare cache e invalidazione. |
| D10 | **tauri-specta** per i tipi | Tipi scritti a mano: divergono. Ancora in RC: se dà problemi, `ts-rs`. |
| D11 | Corpi email **nel DB** (compressi zstd) | File `.eml` su disco: fuori dalla cifratura SQLCipher e più difficili da tenere coerenti. Gli allegati grandi (> 1 MB) vanno invece in una cache su disco cifrata con chiave derivata, scaricati su richiesta. |
| D12 | Microsoft 365 / Exchange **fuori ambito** | La casella da collegare è `@studenti.polito.it` (IMAP Dovecot). L'architettura a provider permette di aggiungere più avanti Microsoft Graph. |
| D13 | Niente JMAP | Nessuno degli account target lo supporta. |
| D14 | **Token MCP con hash SHA-256** (non Argon2) | Il token ha 256 bit di entropia casuale: un hash lento non aggiunge sicurezza e rallenterebbe ogni richiesta. Argon2 serve per segreti a bassa entropia come le password. |
| D15 | **Classificatore Smart Inbox a regole, locale** | Modello di machine learning sul dispositivo: servirebbero dati etichettati e le decisioni non sarebbero spiegabili. LLM o servizi cloud: la posta uscirebbe dal computer. Le regole coprono bene i casi perché le intestazioni (`List-*`, `Auto-Submitted`) sono segnali forti, e l'utente corregge con le regole per mittente. |
| D16 | **Avatar scaricati dal backend** e serviti da protocollo interno | `<img src="https://gravatar.com/…">` direttamente nel WebView: invierebbe cookie e referrer, richiederebbe di allargare la CSP e non permetterebbe cache cifrata né deduplica. |
| D17 | **Composizione come popup interno** alla finestra | Finestra di sistema separata: più complessa da sincronizzare (stato, bozze, scorciatoie) e meno coerente con il layout a isole; si può aggiungere più avanti come opzione. |
| D18 | **Inter + Geist** (richiesta dell'utente) | Sostituiscono la proposta iniziale (Instrument Sans + Newsreader). Inter regge meglio le dimensioni piccole delle liste, Geist dà carattere ai titoli. |
| D20 | **Aggiornamenti da release del repo privato** con token nel portachiavi e `tauri-plugin-updater` guidato dal backend | Repo pubblico solo per le release: niente token, ma un secondo repo e un segreto di scrittura in CI. Repo reso pubblico: il codice diventa visibile. Scelta dell'utente: repo privato. Il plugin da solo non sa leggere un repo privato (l'URL di `latest.json` e dei pacchetti richiedono l'API con token): il backend trova la release con l'API, passa al plugin l'URL API di `latest.json` e sostituisce l'URL del pacchetto con quello API dello stesso file. Firma, download e installazione restano quelli del plugin. |
| D21 | **Certificato di firma del codice nostro** su macOS | Firma ad hoc: il Portachiavi richiederebbe il permesso a ogni aggiornamento. Apple Developer ID (99 $/anno): toglierebbe anche l'avviso di Gatekeeper al primo avvio; rinviato. |
| D19 | **Tiptap** per il rich-text | `contenteditable` a mano: ingestibile tra incolla da Word/web, liste e annulla. Lexical: valido, ma Tiptap ha estensioni pronte (menu `/`, link, immagini, colori) e produce HTML più pulito. |

---

## 8. Registro delle decisioni prese durante lo sviluppo

*(Si aggiorna a ogni fase. Formato: data — decisione — motivo.)*

- 2026-12-20 — Politecnico: si collega solo `@studenti.polito.it`; Microsoft 365 fuori ambito (D12).
- 2026-12-20 — Windows verificato solo in CI (build, test, avvio dell'app in modalità headless); nessuna prova manuale disponibile. Annotato nei limiti noti.
- 2026-12-20 — TimMail non richiede la modalità legacy (TLS 1.2 ECDHE con certificato valido): profilo moderno.
- 2026-12-20 — Revisione 2 su richiesta dell'utente (con sketch): layout a isole e barra laterale comprimibile in icone; font Inter + Geist; nome e colore per account (tavolozza + colore libero); swipe configurabili corti/lunghi nelle due direzioni; firme predefinite per account (nuovi messaggi / risposte); modelli di email con variabili; avatar da rubrica, Gravatar, Libravatar e loghi di dominio; tessere colorate per tipo di allegato; Smart Inbox con categorie; impostazioni estese; sezioni Posta e Calendario separate (D15–D19).
- 2026-12-20 — **Runner di migrazioni scritto in casa** (`crates/store/src/migrations.rs`, su `PRAGMA user_version`) invece di `rusqlite_migration`: l'ultima versione dipende da rusqlite 0.43 e non può convivere con la 0.44 (entrambe dichiarano `links = "sqlite3"`). Sono 40 righe, testate.
- 2026-12-20 — **specta `=2.0.0-rc.28`, tauri-specta `=2.0.0-rc.29`, specta-typescript 0.0.15**, versioni fissate: le RC successive richiedono Rust 1.95, mentre la toolchain locale è la 1.94. La CI usa la stessa versione (`RUST_TOOLCHAIN` nel workflow). Da aggiornare insieme alla toolchain.
- 2026-12-20 — **TypeScript 6.0** invece della 7: typescript-eslint non supporta ancora la 7.
- 2026-12-20 — **OpenSSL vendored 4.1** (tramite `openssl-src`, usato da SQLCipher). Da tenere presente in fase 4: i cifrari e i livelli di sicurezza per la modalità legacy vanno verificati su questa versione, non sulla 3.x.
- 2026-12-20 — `frontend_ready` riceve dal frontend l'esito di una prova di `new Function` (`evalBlocked`): se la CSP non blocca il codice dinamico lo registra come errore e lo smoke test fallisce. È il test del criterio 8 della fase 1, eseguito nel WebView vero.
- 2026-12-20 — **Accenti accessibili**: ogni tinta della tavolozza degli accenti abbassa la luminosità quanto basta perché il testo bianco dei pulsanti resti AA (lime, verde e acqua scendevano a 3,8:1). Un test legge i token da `globals.css` e verifica il contrasto AA di tutte le coppie testo/sfondo nei due temi.
- 2026-12-20 — **Frontend usabile anche fuori da Tauri** (`src/lib/tauri.ts`): nel browser i comandi usano un sostituto in memoria. Serve per provare l'interfaccia nel browser e per i test; non entra nell'app.
- 2026-12-20 — Limite noto in sviluppo su macOS: ogni ricompilazione cambia la firma ad hoc del binario, quindi il Portachiavi chiede di nuovo il permesso di leggere la chiave del database. Nelle build firmate (fase 7) non succede. Per lo sviluppo si possono usare `FLYMAIL_DATA_DIR` e `FLYMAIL_KEYCHAIN_SERVICE` per tenere separati i dati di prova.
- 2026-12-20 — `cargo audit`: nessuna vulnerabilità. Restano 4 avvisi "non più mantenuto" su dipendenze transitive di Tauri e keyring (`paste`, `zbus_names`, `zvariant`, `zvariant_derive`), senza alternative al momento: non bloccano la CI e si rivalutano a ogni fase.
- 2026-12-20 — **Identificatore cambiato da `dev.flymail.app` a `dev.flymail.desktop`** prima che esistano dati veri: Tauri sconsiglia un identificatore che finisce in `.app` (si confonde con l'estensione dei bundle macOS). Da qui in poi non cambia più (cartella dati e servizio del portachiavi ne dipendono).
- 2026-12-20 — **Firma macOS nella CI**: Tauri accetta in `APPLE_CERTIFICATE` solo certificati con nomi Apple e un OU, e `codesign` rifiuta un certificato self-signed non fidato (provato). `release.yml` importa quindi il certificato da sé, lo rende fidato sul runner e lascia firmare Tauri per nome; i segreti si chiamano `MACOS_CERTIFICATE*`. Se un giorno arriva un Apple Developer ID basta passare a `APPLE_CERTIFICATE*` (cambia il requisito di firma: una richiesta del Portachiavi, una volta).
- 2026-12-20 — **Test dell'updater con il plugin vero**: `tauri::test` (app finta) + wiremock come finto GitHub + coppia minisign generata nel test. Copre intestazioni, riscrittura del link di download verso l'API, firma valida accettata, pacchetto alterato e chiave sbagliata rifiutati.
- 2026-12-20 — **Aggiornamenti anticipati a prima della fase 2** su richiesta dell'utente (D20, D21): controllo e installazione dalle Impostazioni, release nel repo privato, token GitHub di sola lettura nel portachiavi, firma minisign obbligatoria, certificato di firma macOS stabile, backup del DB prima delle migrazioni. Dettagli in SECURITY.md §7.
- 2026-12-24 — **OAuth senza il crate `oauth2`**: servono solo due richieste HTTP, PKCE e `state`; scriverle su `reqwest` toglie una dipendenza e permette di distinguere gli errori di Google (`invalid_grant`, `invalid_client`, permessi mancanti).
- 2026-12-24 — **Corpi con `format=full`** invece di `raw`: Gmail restituisce le parti già separate, così gli allegati non si scaricano insieme al testo.
- 2026-12-24 — **"Tutti i messaggi" è una cartella locale** (`__ALL__`): Gmail non ha un'etichetta per l'archivio, quindi la creiamo noi per ogni account.
- 2026-12-24 — **Sanitizzazione in due passaggi**: `ammonia` per l'allowlist di tag e attributi, poi `lol_html` per riscrivere immagini, link e CSS. L'iframe del messaggio non ha `allow-scripts`.
- 2026-12-24 — **Liste per cartella unite in Rust**: la posta unificata esegue una query per cartella sull'indice e unisce le pagine nel codice. Una sola query con `IN (…)` costringeva SQLite a ordinare tutta la casella.
- 2026-12-24 — **Ricerca**: gli operatori valgono in inglese e in italiano. Un valore non capito viene mostrato come avviso e la ricerca non restituisce tutta la posta. Spam e cestino sono esclusi, a meno che la ricerca non nomini una cartella. Il testo dell'utente arriva a SQLite sempre come parametro.
- 2026-12-24 — **Avatar per dominio registrabile** (crate `psl`) e nessuna richiesta per i mittenti presenti solo in spam o cestino: vedi §4.8.
- 2026-12-24 — **Client `Untrusted`** (`net::untrusted`) per ogni indirizzo scelto da un mittente (immagini remote, loghi, icone): raggiunge solo indirizzi IP pubblici, controllati dopo la risoluzione DNS e a ogni redirect.
- 2026-12-24 — **pdf.js senza WebAssembly**: la CSP non permette `wasm-unsafe-eval` e non volevamo allargarla per un'anteprima. Si usano i decoder JavaScript inclusi nel pacchetto, copiati in `/pdfjs/` durante la build insieme a font e mappe dei caratteri (2,9 MB).
- 2026-12-24 — **Colore libero dell'account** limitato a una luminosità tra 0,45 e 0,75 e a una saturazione fino a 0,22, perché striscia e puntino si leggano nei due temi. Nel tema scuro si schiarisce di 0,08, come la tavolozza.
- 2026-12-24 — **Rinviati dalla specifica della Smart Inbox**: riordino delle sezioni, spostamento con trascinamento e "speciali in alto". Non sono nei criteri della fase 2; il trascinamento va progettato insieme agli swipe (fase 3).
- 2026-12-24 — **ammonia aggiornato a 4.2.7** per RUSTSEC-2026-0716 (XSS con il tag SVG `set`), uscito due giorni prima. La nostra allowlist non ammette `svg`, `set` né `math`; ora un test lo verifica. Quando cambia il sanitizzatore in modo visibile va alzata `SANITIZER_VERSION`, così i corpi già salvati vengono ripuliti di nuovo.
- 2026-12-24 — **Storico di Gmail via IMAP**, con un client minimo nostro: per leggere tutta la casella le API costano 20 unità a messaggio su 6.000 al minuto, IMAP non ha quella quota. Servono pochi comandi (`XOAUTH2`, `SELECT`, `FETCH` con le estensioni `X-GM-*`), che `async-imap` non interpreta senza parsing a mano. Resta la scelta per l'IMAP generico della fase 4.
- 2026-12-24 — **Quota di Gmail** distribuita dal client (`gmail/quota.rs`), con precedenza a ciò che l'utente sta aspettando. Gli errori di frequenza non diventano mai avvisi.
- 2026-12-24 — **Log su file** nella cartella dati, a rotazione, senza indirizzi, oggetti né contenuti: servono a capire i problemi di sync di un'app installata.
- 2026-12-24 — **Un'azione è un cambio di etichette per messaggio**: annullare, o tornare indietro quando il server rifiuta, è lo stesso cambio al contrario. Così ogni azione ha la stessa coda e lo stesso percorso di errore.
- 2026-12-24 — **Nessun invio doppio**: se la risposta all'invio si perde, prima di ritentare si cerca il messaggio fra gli inviati (Gmail può cambiare il `Message-ID`: contano anche oggetto e destinatari).
- 2026-12-24 — **Citazione separata dal testo** (`drafts.quote_html`): l'editor non la modifica e quindi non la rovina; si può solo togliere. Gli allegati di bozze e modelli stanno in `blobs`, dentro il database cifrato.
- 2026-12-24 — **Bozze in conflitto**: vince il testo locale non ancora caricato; altrimenti vince Gmail.
- 2026-12-24 — **Link nei messaggi aperti dal backend** (`src-tauri/src/navigation.rs`): WebKit non esegue nessun listener, nemmeno del genitore, in un iframe senza `allow-scripts`. I link chiedono quindi una nuova finestra e il backend li passa al browser o alla composizione. Dopo un clic sul messaggio il focus torna all'app, così le scorciatoie continuano a funzionare.
- 2026-12-24 — **GitHub fa solo la build** (richiesta dell'utente): `release.yml` parte quando su `main` arriva una nuova versione, con un job per architettura e la cache di `main`, che ogni release riusa (quella di un tag non è condivisa). Profilo di release senza LTO completo e con 16 unità di codice: file un po' più grandi, build molto più rapide. Test, clippy, formattazione e audit si eseguono sul Mac prima del push; `ci.yml` li ripete su entrambi i sistemi quando lo si avvia a mano. Limite: un errore dei test solo su Windows si vede solo così; ogni release controlla comunque che l'app di Windows si avvii.
- 2026-12-24 — **Dita sul trackpad** da un monitor di eventi AppKit nel crate `flymail-trackpad`: gli eventi `wheel` del WebView non distinguono dita ferme, rilascio e inerzia. Ammette `unsafe` (l'API non ha un involucro sicuro), come dalla 0.13.3 `flymail-awake`, che tiene sveglio il computer con le API di sistema; tutti gli altri restano con `unsafe_code = "forbid"`.
- 2026-12-24 — **"Ricorda dopo" locale** (tabella `snoozes`): né le API di Gmail né IMAP permettono di impostarlo. Al ritorno la conversazione diventa non letta anche sul server, altrimenti finirebbe fra le lette.
- 2026-12-24 — **Cestinare una bozza di Gmail**: Gmail cambia l'id del messaggio a ogni salvataggio, quindi l'operazione ricorda l'id della bozza e cerca il messaggio attuale. Se Gmail rifiuta di spostarla nel cestino, la bozza viene eliminata, come fa il suo sito: in quel caso non è recuperabile.
- 2026-12-24 — **Cestino e spam escludono le altre cartelle**: Gmail lascia le etichette sui messaggi cestinati, ma l'app non li mostra più in Inviati, Bozze, Speciali o nelle etichette.
- 2026-12-24 — **Client IMAP e SMTP nostri** invece di `async-imap` e `mail-send`: il client IMAP dello storico di Gmail copriva già il parsing, e servivano il controllo del momento in cui un invio diventa incerto e lo stesso stream per rustls e OpenSSL. Provati contro Dovecot e Postfix veri (`tests/docker`).
- 2026-12-24 — **Identità dei messaggi IMAP dalle intestazioni** (SHA-256 troncato a 128 bit), non dall'UID: è ciò che evita i duplicati quando un messaggio cambia cartella o il server rinumera. Due messaggi con le quattro intestazioni identiche sono lo stesso messaggio.
- 2026-12-24 — **Niente ripiego automatico sulla modalità legacy**: se il TLS moderno fallisce la procedura guidata prova che cosa accetta il server, senza credenziali, spiega il motivo e propone la configurazione più sicura che funziona. La decisione resta all'utente.
- 2026-12-24 — **Limite noto**: il numero di messaggi non letti di un account IMAP è calcolato sui messaggi già scaricati, quindi cresce mentre arriva lo storico.
- 2026-12-25 — **iCalendar e vCard senza `calcard`**: per non perdere i campi che non conosciamo serve modificare il file originale riga per riga, e un parser che ricostruisce il file da un modello suo non lo permette. Il formato delle righe è semplice (`core::vobject`, usato da entrambi).
- 2026-12-25 — **Contatti cercati in memoria**: `contacts_fts` è stata eliminata. Qualche migliaio di persone si filtra nel frontend senza passare dal database, e l'autocompletamento usa `known_addresses` e `contact_emails`.
- 2026-12-25 — **Risposte agli inviti**: gli account senza un calendario che riceve gli inviti (IMAP generico, CalDAV senza scheduling) tengono una copia dell'evento senza invitati, così il server non scrive a nessuno. Per Google e iCloud la copia si fa solo a richiesta, perché l'evento lo aggiungono loro.
- 2026-12-25 — **Immagini degli account** chieste al provider ogni 12 ore e tenute nel database (96×96 WebP), come gli avatar.
- 2026-12-25 — **Comandi e Home anticipati** dalla fase 7 su richiesta dell'utente. La Home è facoltativa: l'app continua ad aprirsi sulla posta.
- 2026-12-25 — **Limite noto, Alice Mail (TIM)**: `NO IMAP4 access not allowed` arriva dal server dopo una password giusta. TIM ammette i programmi di posta solo dalla sua rete o con una casella associata a una linea TIM; negli altri casi resta la webmail. L'app lo spiega e riprova da sola, ma non può aggirarlo.
- 2026-12-25 — **Limite noto in sviluppo**: macOS sospende il WebView di una finestra coperta dopo qualche secondo. Le prove automatiche nell'app vera devono essere brevi o tenere la finestra in vista.
- 2026-12-25 — **Servizi per account** (`use_mail`, `use_calendar`, `use_contacts`): ciò che è spento non si sincronizza e non si mostra, ma quello già scaricato resta, così riaccenderlo è immediato.
- 2026-12-25 — **Google Meet**: il link lo crea Google salvando l'evento (`conferenceData.createRequest`), quindi si può chiedere solo per i calendari di Google; per gli altri si incolla un indirizzo.
- 2026-12-25 — **Mail nel tema scuro**: i colori si invertono in luminosità mantenendo la tinta, sul DOM già sanitizzato e senza script nel messaggio; immagini e loghi non si toccano. Un pulsante torna ai colori originali.
- 2026-12-25 — **Eliminazione definitiva da un agente**: i messaggi restano nel cestino finché il server non conferma, a differenza delle altre azioni, che si vedono subito. È l'unica che non si può annullare.
- 2026-12-25 — **Un'altra cartella dati è un'altra app**: con `FLYMAIL_DATA_DIR` non vale l'istanza unica, così le prove girano accanto all'app dell'utente.
- 2026-12-25 — **Niente limiti al minuto per gli agenti** (richiesta dell'utente). Il codice d'esito `rate_limited` resta ammesso nel database, per le righe del registro già scritte.
- 2026-12-25 — **Collegamento con Claude scritto dall'app**: per Claude Desktop si modifica il suo file (solo la nostra voce, il resto resta com'è), per Claude Code si usa il comando `claude`. La prova di connessione avvia `flymail-mcp` come farà il client. Che il client sia arrivato lo si sa dalla sua sessione, non da un'ipotesi.
- 2026-12-25 — **App per Mac compilata sul Mac dell'utente** (richiesta dell'utente, per evitare le code di GitHub), **solo Apple Silicon**. I pacchetti viaggiano con git su un riferimento a parte (`refs/release-assets/vX.Y.Z`), perché git è già autenticato e non serve un token in più; `release.yml` li allega alla release e cancella il riferimento. Le prove di `ci.yml` restano su entrambi i sistemi, ad avvio manuale.
- 2026-12-25 — **Impostazioni senza migrazioni**: ogni nuova voce ha un valore predefinito in `core::settings`, quindi le impostazioni salvate dalle versioni precedenti restano valide.
- 2026-12-25 — **Esportazione delle impostazioni** (`store::portable`): preferenze, firme, modelli e regole in un file JSON leggibile. Restano fuori account, segreti e ciò che vale solo su quel computer (calendario predefinito, account silenziati, connessione degli agenti).
- 2026-12-25 — **Link senza tracciamento**: i parametri noti si tolgono quando il messaggio viene mostrato, pezzo per pezzo e senza riscrivere il resto, perché alcuni link sono firmati.
- 2026-12-25 — **Limite noto**: i calendari di Google hanno promemoria predefiniti che l'app non legge ancora: per gli eventi che li usano l'avviso arriva 10 minuti prima.
- 2026-12-26 — **Dispositivi uguali attraverso un account dell'utente**, non un servizio nostro (approvato dall'utente). Scartati: iCloud Drive o Google Drive (altri permessi, non per tutti), un server nostro (costi, fiducia). La cifratura è end-to-end con un codice che l'utente copia o inquadra.
- 2026-12-26 — **Un messaggio per dispositivo** invece di uno comune: IMAP non ha una scrittura condizionata affidabile ovunque, e due dispositivi che riscrivono lo stesso messaggio si perderebbero le modifiche.
- 2026-12-26 — **Persone come categoria vera** (richiesta dell'utente): stesso trattamento di Comunicazioni, Notifiche e Newsletter, in blu.
- 2026-12-26 — **Android con lo stesso frontend**: una variante CSS (`phone:`) e un guscio a parte, non una seconda app. Ciò che i due gusci fanno in comune sta in `features/shell/use-shell.ts`: la prima prova sull'emulatore ha trovato quello del telefono senza gli ascoltatori degli eventi.
- 2026-12-26 — **Niente Firebase**: le notifiche push richiederebbero un nostro server che legge la posta. Al suo posto controlli periodici o una connessione sempre aperta, a scelta.
- 2026-12-26 — **Un client OAuth solo, di tipo desktop, anche sul telefono**: il ritorno su loopback funziona anche con il browser di Android e non obbliga a registrare la firma dell'APK nel progetto Google dell'utente.
- 2026-12-26 — **Niente agenti sul telefono**: Android non ha client MCP locali e chiuderebbe il server appena l'app va in sottofondo.
- 2026-12-26 — **APK solo per ARM a 64 bit**: è il processore di ogni telefono recente, e il pacchetto resta di circa 43 MB.
- 2026-12-26 — Android: tra un giro di `WorkManager` (minimo 15 minuti) e l'altro, una sveglia esatta controlla solo la posta (predefinito 5 minuti) — niente notifica fissa e avviso entro l'intervallo scelto; un servizio in primo piano resta per chi vuole la posta subito.
- 2026-12-26 — Bozze: il numero è quello delle bozze sul server più quelle non ancora salvate lì — così è uguale su ogni dispositivo e non dipende da dove è stata scritta la bozza.
- 2026-12-26 — Tracciatori: nel dubbio un'immagine non è un tracciatore, e il blocco si può spegnere — toglierne una vera rovina il messaggio, e chi ha scelto *Carica sempre* l'ha già accettato.
- 2026-12-28 — **`CHANGELOG.md` è l'unica fonte delle novità**: l'app la incorpora, `release.yml` ne copia la sezione nella release e `release-mac.sh` si ferma se manca — scritte una volta, uguali ovunque, leggibili anche senza rete.
- 2026-12-28 — Android: nel lettore il fuoco non torna alla pagina quando si seleziona del testo — serviva a WebKit per la tastiera, ma su Android chiudeva il menu *Copia*.
- 2026-12-28 — Android: il colore dell'account negli avvisi è una linea in un nostro layout o un anello disegnato nell'avatar, a scelta dell'utente — il titolo colorato non si può: `Notification` ne toglie gli stili. Gruppi per account in entrambi i casi, perché Android 16 raccoglie comunque.
- 2026-12-31 — «Avvisami se non rispondono» vale per il messaggio inviato, riconosciuto dal suo `Message-ID` — la conversazione di un messaggio nuovo non esiste ancora quando parte, e su IMAP non c'è un altro modo di ritrovarla.
- 2026-12-31 — Disiscriversi non tocca i messaggi già ricevuti e non blocca il mittente — chi vuole toglierli ha già *Cestina* e *Segnala come spam*, e una richiesta riuscita non prova che il mittente la rispetti.
- 2026-12-31 — Aiuto dell'AI: Claude Code sul computer e il modello del telefono su Android, su scelta dell'utente — nessuna chiave da gestire e nessun nostro server. Il modello di Apple funzionava ma è stato scartato dall'utente.
- 2026-12-31 — Android: Settimana mostra tre giorni che scorrono e Mese ha l'elenco sotto — sette colonne in 360 px non lasciano leggere né toccare.
- 2026-12-31 — Comandi all'AI con tre livelli di autonomia, scelti nelle impostazioni e nel pannello — scelta dell'utente. Il predefinito mostra tutto prima di agire, perché un comando può leggere testi scritti da altri.
- 2026-12-31 — Comandi con gli strumenti MCP già esistenti invece di strumenti nuovi — stessi controlli, stesse descrizioni e lo stesso registro degli agenti.
- 2026-12-31 — Tre sfumature per l'AI (Aurora, Nebulosa, Notte), una per tema — scelta dell'utente; nel menu dei comandi è l'unico colore ammesso.
