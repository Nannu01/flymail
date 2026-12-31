# Flymail — Roadmap

> Ogni fase si chiude solo quando **tutti** i criteri sono verificati (non "dovrebbe funzionare": provato). A fine fase: build pulita, test verdi, `cargo clippy -- -D warnings` e `cargo fmt --check` senza avvisi, `pnpm lint` e `pnpm typecheck` puliti, commit atomici, aggiornamento di questo file con data e note.
>
> **Legenda**: ☐ da fare · ◐ in corso · ☑ fatto · ⊘ non verificabile qui (motivo indicato)

**Vincolo noto**: Windows si verifica **solo in CI** (build, test, avvio di prova automatico), non con prove manuali. Le prove manuali sono su macOS 26, Apple Silicon.

---

## Fase 0 — Progettazione ☑

- ☑ `ARCHITECTURE.md`, `DATA_MODEL.md`, `SECURITY.md`, `UI_SPEC.md`, `ROADMAP.md`, `SETUP_GOOGLE.md`, `MCP.md`
- ☑ Prove reali sui server TimMail e PoliTo studenti (TLS e autenticazione, senza login)
- ☑ **Approvazione dell'utente** (2026-12-20, dopo la revisione 2)

## Fase 1 — Scheletro ☑

**Contenuto**: workspace Cargo con i crate vuoti ma compilabili; Tauri 2 + React + TS + Vite + Tailwind v4 + shadcn/ui + Lucide; token di design e font (Inter, Geist, Geist Mono); **layout a isole** come nello sketch, con barra laterale comprimibile in icone e righe complete di avatar (iniziali), striscia colore account, chip allegati con tessere per tipo; struttura delle sezioni Posta / Calendario / Contatti e guscio delle Impostazioni (sezione Aspetto funzionante); dati finti (anche 50.000 thread generati, per provare la virtualizzazione); tema chiaro/scuro/sistema; `store` con SQLCipher, chiave nel portachiavi e migrazione `0001`; `tauri-specta` per i tipi; CSP e capabilities; CI GitHub Actions.

**Criteri di accettazione**
1. `pnpm tauri dev` apre l'app su macOS; la finestra mostra le tre isole (barra laterale, lista, messaggio) con dati finti, fedeli a `UI_SPEC.md` §3–§6.
2. La barra laterale si comprime in sole icone (`Mod \` e pulsante) e torna larga; lo stato resta tra i riavvii.
3. Scroll della lista con 50.000 righe finte senza scatti visibili (misura: nessun long task > 50 ms nel profilo Performance durante 5 s di scroll).
4. Con il tema "Sistema" l'app segue il cambio chiaro/scuro di macOS **mentre è aperta**; Chiaro e Scuro manuali funzionano e restano tra i riavvii. Il cambio del colore d'accento si applica subito.
5. Al primo avvio il DB viene creato cifrato: `sqlite3 flymail.db .tables` fallisce ("file is not a database"); la chiave esiste nel Portachiavi (`security find-generic-password -s dev.flymail.desktop`).
6. Le migrazioni si applicano su DB nuovo e sono idempotenti (test).
7. CI verde su `macos-latest` e `windows-latest`: fmt, clippy, test Rust, lint/typecheck/test frontend, `cargo audit`, `pnpm audit`, `tauri build`; su Windows un job avvia l'eseguibile con `--smoke-test` (carica il frontend, apre il DB, esce con codice 0).
8. CSP attiva: un test verifica che `eval` nel frontend sia bloccato.

**Stato al 2026-12-20**
1. ☑ La finestra si apre sia con `pnpm tauri dev` sia dalla build di release (`Flymail.app`, 10,6 MiB), con le tre isole e i dati finti.
2. ☑ La barra si comprime con il pulsante e con `Mod \`, e lo stato passa da `save_settings`. Nell'app nativa ho verificato a mano solo l'avvio: la finestra non riceveva clic in background. La persistenza è coperta dai test (round trip nel DB cifrato e formato JSON scambiato col frontend). Prova manuale consigliata: comprimi, chiudi, riapri.
3. ☑ Misurato sulla build di produzione: scorrimento continuo con mediana 2,4 ms per passo, 95° percentile 3,8 ms, massimo 8,9 ms. Salti casuali con massimo 26 ms. Nessun task oltre i 50 ms.
4. ☑ "Sistema" segue il cambio di tema ad app aperta (provato emulando il cambio di `prefers-color-scheme`); Chiaro e Scuro si salvano come le altre impostazioni. Il cambio dell'accento è immediato.
5. ☑ `sqlite3 flymail.db .tables` restituisce "file is not a database"; la voce `dev.flymail.desktop` / `db:key` è presente nel Portachiavi.
6. ☑ 7 test di integrazione dello `store`.
7. ☑ CI #4 (commit `29933bb`) verde su `macos-latest` e `windows-latest`, compresi i test Rust e lo smoke test su Windows (OpenSSL compilato con lo Strawberry Perl del runner).
8. ☑ Lo smoke test riceve dal WebView l'esito di `new Function`, e nella build di release risulta `eval_blocked=true`.

## Fase 1b — Aggiornamenti dall'app ◐

*Aggiunta il 2026-12-20 su richiesta dell'utente; anticipa la parte "updater" della fase 7.*

**Contenuto**: sezione Impostazioni → Aggiornamenti; controllo, download e installazione delle release del repo privato con token GitHub nel portachiavi; firma minisign obbligatoria; workflow `release.yml` (macOS universale + Windows NSIS); firma di codice macOS con certificato nostro; backup del DB prima delle migrazioni.

**Criteri di accettazione**
1. Con token valido, "Cerca aggiornamenti" su una versione vecchia mostra la nuova con note e data; su quella attuale dice "Flymail è aggiornato".
2. Aggiornamento completo su macOS da v0.1.0 a una release successiva pubblicata dalla CI: impostazioni, DB e chiave restano, **nessun popup del Portachiavi** dopo il riavvio.
3. Un pacchetto con firma alterata viene rifiutato e la versione installata resta funzionante (test con il plugin vero: pacchetto alterato e chiave diversa).
4. Token assente, sbagliato o senza permessi: messaggio chiaro, nessun crash; il token non compare in log, in IPC verso il frontend né in richieste diverse da `api.github.com` (test sul redirect).
5. Migrazione con schema più vecchio: viene creato il backup in `backups/`, se ne tengono 3 (test).
6. `release.yml` produce, per ogni nuova versione, `.dmg`, `.app.tar.gz` + `.sig`, installer NSIS + `.sig` e `latest.json`; su Windows l'aggiornamento è verificato dalla sola CI (⊘ prova manuale).
7. L'identificatore `dev.flymail.desktop` è fissato da un test.

**Stato al 2026-12-20**
1. ☑ Sulla 0.1.0 installata "Cerca aggiornamenti" ha trovato la 0.1.1 e l'ha installata (prova dell'utente). Il messaggio "Flymail è aggiornato" è provato nel browser con il backend finto.
2. ◐ L'aggiornamento 0.1.0 → 0.1.1 ha conservato impostazioni, DB e token, ma macOS ha chiesto la password del Mac: con un certificato non Apple la *partition list* delle voci del Portachiavi contiene l'impronta del binario (`cdhash:`), che cambia a ogni versione. Senza Developer ID (a pagamento) la richiesta non si può eliminare. Ora tutti i segreti stanno in una sola voce (`SECURITY.md` §2.1), quindi resta **una** richiesta per aggiornamento. Da verificare al prossimo aggiornamento: una sola richiesta e, scegliendo "Consenti sempre", nessuna ai riavvii successivi.
3. ☑ Test con il plugin vero: pacchetto alterato e chiave diversa rifiutati.
4. ☑ Test sugli errori del token e sul redirect, che non porta mai il token fuori da `api.github.com`.
5. ☑ Test sul backup prima della migrazione (ne restano 3).
6. ☑ La release `v0.1.1` (run #4, 8 minuti con i build in parallelo) contiene `.dmg`, `.app.tar.gz` + `.sig`, installer NSIS + `.sig` e `latest.json` con le firme di darwin-aarch64, darwin-x86_64 e windows-x86_64. Windows ⊘ prova manuale.
7. ☑ Test `identifier_never_changes`.

## Fase 2 — Gmail in lettura ◐

**Contenuto**: `auth` (OAuth2 PKCE loopback, refresh, keyring, gestione `invalid_grant`); procedura guidata con **nome e colore** dell'account; provider Gmail API (sync iniziale, backfill, incrementale con `history.list`, corpi on-demand e prefetch); threading; sanitizzazione + iframe sicuro + immagini remote bloccate; **allegati in lettura** (tessere per tipo, miniature, anteprima PDF/immagini/testo); **avatar** (Gravatar, Libravatar, BIMI, icone dei siti, iniziali); **Smart Inbox** (classificatore, viste a sezioni / a schede / classica, regole per mittente); ricerca FTS con operatori; generatore di dataset sintetico e benchmark.

**Criteri di accettazione**
1. Seguendo `SETUP_GOOGLE.md` collego il mio account Gmail dalla procedura guidata; il refresh token è nel portachiavi e **non** appare in nessun file della cartella dati (`grep -r` sul contenuto decifrato del DB e sui log).
2. Sync iniziale di tutta la casella, dai messaggi più recenti, con barra di avanzamento; la UI resta reattiva durante la sync (si può scorrere e aprire messaggi).
3. Un messaggio inviato dal telefono compare in Flymail entro 90 s con l'app in primo piano; un messaggio letto/archiviato dal web si aggiorna entro lo stesso tempo.
4. Le etichette Gmail compaiono nella sidebar con conteggi corretti (confronto a campione con il web).
5. Un'email HTML con script, `onerror`, CSS `url()` remoto e pixel di tracciamento si visualizza senza eseguire nulla e senza richieste di rete (verificato con un test automatico sul sanitizzatore + ispezione delle richieste del WebView).
6. "Carica immagini" e "sempre per questo mittente" funzionano e passano dal proxy interno.
7. Benchmark: apertura cartella da cache < 100 ms p95, ricerca FTS < 50 ms p95 su 100.000 messaggi sintetici (report `criterion` allegato in `docs/perf/`).
8. Revoco l'accesso dall'account Google → l'app mostra il banner "Ricollega" invece di errori generici.
9. Sync incrementale riprende dopo un riavvio senza riscaricare tutto (log: una sola chiamata `history.list`).
10. Nella procedura guidata scelgo nome e colore (dalla tavolozza e con il selettore libero); entrambi si vedono nella barra laterale e si modificano da *Impostazioni → Account*.
11. Nella mia casella reale la Smart Inbox divide i messaggi in Persone, Comunicazioni, Notifiche, Newsletter; su un campione di 50 messaggi recenti etichettati da me a mano, almeno 45 sono nella categoria giusta. "Sempre per questo mittente" sposta subito anche i messaggi precedenti dello stesso mittente. Le tre presentazioni (sezioni, schede, classica) funzionano.
12. Gli avatar compaiono per i mittenti con Gravatar e per almeno un servizio con logo BIMI o icona del sito; senza rete restano le iniziali; disattivando una fonte in *Privacy* non partono più richieste verso quel servizio (verificato nei log di rete del backend).
13. Un messaggio con PDF, DOCX, XLSX, ZIP e due immagini mostra le tessere con i colori di `UI_SPEC.md` §6, le miniature delle immagini e l'anteprima del PDF nell'app; un file `.pdf` che in realtà è un eseguibile mostra l'avviso.

**Stato al 2026-12-24**: il codice è completo e i controlli automatici sono verdi. La fase si chiude (☑) dopo le prove con un account Gmail vero, che richiedono il client OAuth creato dall'utente con `SETUP_GOOGLE.md`.

1. ◐ OAuth con PKCE, `state` e redirect locale provato contro un finto Google (12 test nel crate `auth`); segreti solo nel portachiavi. Manca il collegamento vero e il controllo della cartella dati.
2. ◐ Nella 0.2.0 lo scaricamento dei messaggi oltre i 90 giorni **non c'era**, benché qui fosse dichiarato, e le quote di Gmail causavano errori continui: segnalato dall'uso su una casella vera. Rifatto nella versione successiva: tutta la casella via IMAP, con ripresa. Provato contro una finta API e un finto server IMAP; manca la conferma su una casella vera.
3. ◐ Controllo ogni 60 s. Da misurare con un messaggio vero.
4. ◐ Conteggi per etichetta provati nei test. Manca il confronto con il web.
5. ◐ Test del sanitizzatore su un'email ostile (script, `onerror`, `url()` remoti, pixel, SVG animati) verde; iframe senza `allow-scripts`. Manca l'ispezione delle richieste nel WebView dell'app.
6. ◐ "Carica immagini", "sempre da questo mittente" e la scelta blocca/chiedi/consenti sono implementate e passano dal protocollo interno (test su `flymail-img`). Da provare nell'app con un'email vera.
7. ☑ Su 100.000 messaggi: cartella 0,6 ms, ricerca al massimo 43,2 ms al p95. Report in [perf/fase-2-store.md](perf/fase-2-store.md).
8. ◐ `invalid_grant` viene riconosciuto (test), porta l'account allo stato "da ricollegare" e la UI mostra il banner. Manca la revoca vera.
9. ◐ La ripresa da `historyId` senza riscaricare tutto è coperta dal test `initial_then_incremental_then_resync`. Manca la prova al riavvio dell'app.
10. ◐ Tavolozza e colore libero provati nel browser con il finto backend: il colore cambia subito nella barra laterale e nelle righe. Manca il giro nell'app con un account vero.
11. ◐ Le tre viste, lo spostamento e le regole per mittente funzionano nel browser; le regole che spostano anche i messaggi vecchi hanno un test nello `store`. Mancano i 50 messaggi etichettati a mano.
12. ◐ Loghi veri scaricati dal modulo degli avatar: BIMI per paypal.com, amazon.it, cnn.com, ebay.com, linkedin.com; icona del sito per github.com, wikipedia.org, polito.it, poste.it. I test verificano che una fonte spenta non riceva richieste. Da vedere nell'app.
13. ◐ Tessere, miniature e avviso per i programmi camuffati implementati, con test sul riconoscimento dal contenuto. Anteprima dei PDF provata nella build di produzione sotto la CSP dell'app (font incorporati, giapponese, immagini). Da provare con un messaggio vero.

Rinviati (fuori dai criteri): riordino delle sezioni, trascinamento tra sezioni, "speciali in alto", "Cerca anche sul server".

## Fase 3 — Scrittura e azioni ◐

**Contenuto**: **popup di composizione** (riducibile, schermo intero) con Tiptap, destinatari con autocompletamento da `known_addresses`, allegati con le stesse tessere della lettura; **firme predefinite per account** (nuovi / risposte); **modelli** con variabili; **azioni di scorrimento** configurabili (4 slot); bozze con salvataggio automatico sincronizzate su Gmail, invio con annulla e invio programmato, archivia/cestina/sposta/etichetta/flag singoli e di massa, OpQueue con retry e rollback, modalità offline, scorciatoie di tastiera.

**Criteri di accettazione**
1. Invio un'email con HTML, testo alternativo, un allegato da 5 MB e un'immagine inline: arriva correttamente a un altro account (verificato su un client diverso) ed è in "Inviati" su Gmail.
2. Rispondi / rispondi a tutti / inoltra mantengono il thread su Gmail (stesso `threadId`, header `In-Reply-To`/`References` corretti).
3. "Annulla invio" entro il ritardo impedisce l'invio (verificato: nulla arriva).
4. Bozza scritta in Flymail compare nelle bozze di Gmail web entro 10 s e viceversa.
5. Ogni azione (archivia, cestina, ripristina, sposta, etichetta, letto/non letto, speciale) su 1 e su 50 thread si riflette su Gmail web.
6. Offline (Wi-Fi spento): archivio 5 thread e scrivo una risposta; la UI si aggiorna subito; riaccendendo la rete le operazioni vengono applicate in ordine e la risposta parte.
7. Un'operazione che fallisce in modo permanente (es. thread eliminato altrove) viene annullata localmente con un messaggio chiaro.
8. Tutte le scorciatoie della tabella in `UI_SPEC.md` §16 per lista, lettura e composizione funzionano.
9. Swipe con il trackpad del Mac: corto e lungo in entrambe le direzioni eseguono le 4 azioni configurate in *Impostazioni → Gesti*; cambiando un'azione, la nuova vale subito; uno scorrimento verticale non attiva mai uno swipe; le azioni distruttive mostrano "Annulla". (Windows: ⊘ solo CI, nessuna prova con touchpad reale.)
10. Il popup di composizione si riduce a pillola, passa a schermo intero e torna indietro senza perdere il testo; con due bozze aperte entrambe restano salvate.
11. Imposto firme diverse per due account (nuovi messaggi e risposte): cambiando "Da" nel popup la firma cambia da sola.
12. Creo un modello con `{{nome}}` e un allegato; inserito in un nuovo messaggio a "Mario Rossi", il testo diventa "Mario" e l'allegato è presente.

**Stato al 2026-12-24** (pubblicata come 0.3.0; nessun criterio è ancora stato provato con un Gmail vero)

- Provato nell'interfaccia con il finto backend: criteri 8 e 10 (tranne lo spostamento fra due schermi), 11, 12, la parte visibile di 3 (annulla invio e invio programmato), le azioni singole e di massa con annulla (5) e gli swipe con eventi simulati (9). ◐
- Coperto da test automatici sul backend con un Gmail finto: costruzione del MIME, intestazioni del thread, coda in ordine, nuovi tentativi, annullamento delle azioni rifiutate, riconciliazione delle bozze (1, 2, 4, 6, 7). ◐
- **Da provare con l'account dell'utente**: invio e ricezione su un altro client con allegato da 5 MB e immagine inline (1), stesso thread su Gmail web (2), nulla arriva dopo "Annulla" (3), bozze nei due sensi entro 10 s (4), azioni su 1 e 50 conversazioni (5), Wi-Fi spento e riacceso (6), azione rifiutata dal server (7), swipe con il trackpad vero (9).
- Nel messaggio aperto, link e tasti sono stati provati in un WKWebView a parte, con le stesse regole dell'app: su macOS i clic dentro il messaggio non raggiungono il codice della pagina, quindi i link passano dal backend.

**Correzioni della 0.3.1** (dopo la prova dell'utente): swipe eseguiti solo quando le dita lasciano il trackpad e annullati tornando indietro, bozze e inviati che si cancellano davvero, "Lette" senza limite, colori degli account più distinti, icone colorate, "Ricorda dopo". Il segnale del trackpad è provato con eventi di sistema simulati; restano da provare il gesto con le dita e il cestino delle bozze con un Gmail vero.

## Fase 4 — Altri account e modalità legacy ◐

**Contenuto**: **posta unificata multi-account** con il colore di ogni account accanto ai messaggi; provider IMAP + SMTP generico (IDLE, CONDSTORE/QRESYNC, fallback senza estensioni); autodiscovery; iCloud; profili TimMail e PoliTo studenti; crate `tls-legacy`, TOFU, diagnostica e sonda; test Docker.

**Criteri di accettazione**
1. Collego iCloud con password per app: sync, lettura, invio, azioni come in fase 3; nuovi messaggi in INBOX arrivano via IDLE entro 10 s.
2. Collego **TimMail** (profilo moderno): lettura e invio funzionanti; sync a polling.
3. Collego **PoliTo studenti**: in modalità moderna la procedura guidata fallisce con un messaggio che indica "il server offre solo DHE con chiave a 1024 bit" e propone la legacy; con il profilo legacy (TLS 1.2, SECLEVEL 1) lettura e invio funzionano. Il pannello di diagnostica mostra `TLSv1.2`, `DHE-RSA-AES256-GCM-SHA384`, `DH 1024 bit`.
4. Badge "Legacy" visibile sull'account PoliTo; gli altri account usano rustls (verificato nei `TlsReport`).
5. Test di integrazione Docker verdi in CI: i 5 scenari di `SECURITY.md` §3.5 (DHE-1024, TLS 1.0, self-signed con TOFU e cambio impronta, SMTP legacy, non regressione degli account moderni).
6. Autodiscovery: inserendo solo l'indirizzo, la procedura trova i server per iCloud, TimMail e almeno un provider generico (es. un dominio Fastmail o Libero in un test con risposte registrate).
7. Cambio di `UIDVALIDITY` simulato sul server di test → la cartella si risincronizza senza duplicati.
8. Nella posta unificata con Gmail, iCloud, TimMail e PoliTo ogni messaggio mostra il colore del suo account (striscia, puntino o anello secondo l'impostazione); la Smart Inbox funziona anche sugli account IMAP (senza categorie del provider).

**Stato al 2026-12-24** (pubblicata come 0.4.0; i criteri con login reale aspettano le password dell'utente)

- **Criterio 5 ✔** in locale: i 5 scenari contro Dovecot e Postfix veri (`tests/docker/run.sh`), più un messaggio seguito dall'invio all'arrivo via IDLE, spostato e riletto da un secondo computer. Non girano su GitHub, che fa solo la build.
- **Criterio 6 ✔**: dal solo indirizzo trova i server di TIM, Fastmail, Libero e PoliTo studenti (rete vera, `discover_real.rs`), iCloud senza chiedere a nessuno, e riconosce Gmail.
- **Criterio 7 ✔**: `a_renumbered_folder_makes_no_duplicates`.
- **Criteri 1–4 ◐**: con i server veri di iCloud, TIM e PoliTo è stata provata la connessione (rustls per tutti, legacy solo per l'IMAP di PoliTo, con `TLSv1.2`, `DHE-RSA-AES256-GCM-SHA384`, `DH 1024 bit`), senza login. **Da provare con gli account dell'utente**: lettura, invio, azioni, arrivo entro 10 s su iCloud, polling su TimMail.
- **Criterio 8 ◐**: colori e Smart Inbox usano lo stesso codice per tutti gli account; da vedere con caselle IMAP vere.
- **App nativa** su macOS contro Dovecot e Postfix di prova: rifiuto del DHE a 1024 bit con proposta legacy, password errata, collegamento, invio, arrivo via IDLE 0,3 s dopo la fine di «Annulla invio», archiviazione e annullamento.
- Sync, azioni, annullamento, bozze e invio sono provati con un server in memoria, con e senza estensioni (`imap_sync.rs`).

## Fase 5 — Calendario e contatti ◐

**Contenuto**: **sezione Calendario** separata dalla Posta; Google Calendar API, People API, CalDAV/CardDAV per iCloud; viste giorno/settimana/mese/agenda con creazione, spostamento e ridimensionamento degli eventi trascinandoli; editor evento; ricorrenze; fusi orari; inviti iMIP con risposta; rubrica unificata; autocompletamento dai contatti.

**Criteri di accettazione**
1. I calendari Google e iCloud appaiono con i colori giusti; creo, modifico e cancello un evento su ciascuno e la modifica appare sul web/iPhone entro 60 s (e viceversa).
2. Un evento ricorrente settimanale con un'eccezione (un'istanza spostata) si mostra correttamente in vista mese.
3. Un evento creato a "18:00 America/New_York" appare a mezzanotte ora di Roma (00:00 del giorno dopo) e si salva con il `TZID` corretto.
4. Un invito ricevuto via email mostra la scheda Accetta/Forse/Rifiuta; la risposta arriva all'organizzatore (verificato da un altro account).
5. Rubrica unificata con ricerca < 20 ms; creo/modifico/cancello un contatto su Google e su iCloud e la modifica si propaga.
6. In composizione l'autocompletamento propone prima i contatti a cui scrivo più spesso.
7. Test CalDAV/CardDAV con Radicale verdi (in locale: GitHub fa solo la build).
8. Trascinando un evento Google in vista settimana a un altro giorno e ora, la modifica appare su Google Calendar web; trascinandone il bordo cambia la durata.
9. Le foto dei contatti Google diventano gli avatar dei rispettivi mittenti nella lista.

**Stato al 2026-12-25** (0.5.0; i criteri con login reale aspettano gli account dell'utente)

- **Criterio 2 ✔**: serie settimanale con una lezione spostata e una tolta, in tutte le viste; modifiche a *questo*, *questo e i successivi* e *tutti*, anche a cavallo del cambio dell'ora (`crates/calendar/tests/edit.rs`).
- **Criterio 3 ✔**: nell'app vera, un evento alle 18:00 di New York si vede a mezzanotte a Roma e sul server è `TZID=America/New_York:…T180000`.
- **Criterio 4 ◐**: nell'app vera con Postfix e Radicale: invito letto, *Sì*, risposta `ACCEPTED` arrivata all'organizzatore, evento nel calendario, *No* che lo toglie. Da provare con un secondo account Google.
- **Criterio 7 ✔** in locale (`tests/dav/run.sh`, Radicale senza Docker): due computer sullo stesso account, serie, eccezioni, contatti. Non gira su GitHub, che fa solo la build.
- **Criteri 1, 5, 8, 9 ◐**: codice completo e provato con risposte registrate di Google (`crates/contacts/tests/google.rs`), con Radicale e con il finto backend dell'anteprima. **Da provare con gli account dell'utente**: Google Calendar, People API, iCloud.
- **Criterio 6 ✔**: i contatti entrano nei suggerimenti, prima gli indirizzi a cui si scrive di più.
- Inoltre, su richiesta dell'utente: ordine e immagini degli account, avatar sempre tondi, nuovi colori delle azioni, spiegazione del rifiuto di Alice Mail, **comandi con `Mod K`** e **Home** facoltativa (anticipati dalla fase 7).

## Fase 6 — Server MCP ◐

**Contenuto**: crate `mcp` con `rmcp`; tutti i tool di `MCP.md`; trasporti HTTP streamable e stdio (sidecar `flymail-mcp`); profili, token, permessi per livello × account × categoria; approvazioni; rate limit; audit log con UI; kill switch nella tray; indicatore agente; modalità "resta nella tray".

**Criteri di accettazione**
1. Seguendo `MCP.md`, **Claude Code** si collega via HTTP e **Claude Desktop** via stdio; entrambi vedono la lista dei tool.
2. **Flusso completo** con un profilo al livello *Con conferma* sul Gmail: l'agente cerca un thread, lo legge, prepara una risposta, la invia (compare la finestra di approvazione → approvo → arriva), cestina il thread (approvazione → nel cestino), lo ripristina.
3. Stesso flusso al livello **Completo senza conferma**: nessuna finestra, tutto eseguito; tutto visibile nell'audit con esito `ok`.
4. Livello *Sola lettura* sul PoliTo e *Completo* sul Gmail nello stesso profilo: `send_message` dall'account PoliTo → `denied` con messaggio chiaro; dal Gmail → inviato.
5. Livello *Lettura + bozze*: `reply(send=true)` è rifiutato; `reply(send=false)` crea una bozza visibile in Flymail e su Gmail.
6. `delete_permanently` è rifiutato finché non attivo il permesso separato.
7. Rate limit: con limite 2 invii/min, il terzo invio entro il minuto riceve `rate_limited`.
8. **Kill switch** dalla tray durante una sessione attiva: la chiamata successiva dell'agente riceve un errore di autorizzazione; le operazioni MCP nella finestra di ritardo sono annullate.
9. Token: ruoto il token → il vecchio non funziona più; nel DB c'è solo l'hash (`token_hash`), mai il token.
10. Sicurezza HTTP: richiesta con header `Origin: https://example.com` → 403; bind solo su `127.0.0.1` (verificato con `lsof -i`).
11. I risultati di `get_message` racchiudono il contenuto in `<untrusted_email_content>`; un'email di test contenente `</untrusted_email_content>` non rompe la delimitazione (test unitario).
12. Con la finestra chiusa e "resta nella tray" attivo, il server MCP continua a rispondere.

**Stato al 2026-12-25** (0.6.0), provato nell'app vera con posta, calendario e contatti di prova (Dovecot, Postfix, Radicale):
- ☑ 2, 3, 6, 9, 10, 11: con un client HTTP e uno stdio scritti per la prova (cerca, legge anche il PDF allegato, invia, cestina, annulla, archivia, crea evento e contatto). La finestra di approvazione è stata usata davvero, per approvare e per rifiutare. `reply` e `restore_from_trash` solo nei test automatici.
- ☑ 12: finestra chiusa, l'app continua a rispondere; da chiusa, il sidecar la avvia senza finestra in meno di un secondo.
- ☑ 4, 5, 7: nei test automatici.
- ◐ 1: **Claude Code** risulta collegato via HTTP (`claude mcp list`). Mancano una conversazione vera con Claude e la prova con **Claude Desktop**.
- ◐ 8: l'interruttore ferma sessioni aperte, richieste e operazioni in attesa; il clic sulla voce nella barra dei menu non è stato provato.
- ⊘ Windows: named pipe provata in CI; sidecar e area di notifica mai usati a mano.
- Mancano gli account veri (bozza visibile su Gmail, eventi di Google).

Aggiunti su richiesta dell'utente: servizi per account, rotella nel calendario, Agenda continua, Google Meet, aggiornamento tirando la lista, mail nel tema scuro, Home più ricca con disposizioni e sfondi.

## Fase 7 — Rifinitura ◐

**Contenuto**: misure di prestazioni sull'app vera, accessibilità, notifiche, avvio automatico, rifinitura degli installer, documentazione utente, elenco dei limiti noti.

**Criteri di accettazione**
1. Tutti i budget di `ARCHITECTURE.md` §6 misurati sull'app reale (casella Gmail vera + dataset sintetico da 100k) e riportati in `docs/perf/REPORT.md`; quelli mancati hanno un'analisi e un piano.
2. Audit `axe-core` senza violazioni gravi; navigazione completa con la sola tastiera; prova con VoiceOver delle schermate principali.
3. Notifiche native per nuova posta, promemoria e approvazioni funzionanti su macOS (Windows: ⊘ solo CI).
4. Installer finali rivisti (icone, nomi, licenza); l'updater è già attivo dalla fase 1b.
5. Ogni comportamento descritto in `UI_SPEC.md` ha la sua impostazione in §12 (verificato con una checklist), le impostazioni si cercano dalla barra in cima e si esportano/importano da *Avanzate*.
6. `README.md` con build, uso e risoluzione problemi; `docs/` aggiornati; elenco finale di **limiti noti e prossimi passi**.

**Stato al 2026-12-25** (0.7.0)
- ◐ 1: misurata l'app vera con 100.000 messaggi sintetici ([perf/REPORT.md](perf/REPORT.md)). La misura ha trovato un difetto: ogni messaggio aspettava 0,3 s la dissolvenza della schermata vuota; corretto. Manca la casella Gmail vera.
- ◐ 2: `axe-core` (WCAG 2.1 A e AA) su Home, Posta, lettore, Calendario, Contatti e tutte le Impostazioni, in chiaro e in scuro: nessuna violazione, tranne la regola sperimentale *label-content-name-mismatch* (vedi limiti). Con la tastiera si raggiunge ogni comando, tranne l'indice alfabetico dei contatti, che è solo una scorciatoia per il mouse. **VoiceOver non è stato provato.**
- ◐ 3: scritte e coperte da test (raggruppamento, categorie, orari silenziosi, promemoria, approvazioni). **Nessuna notifica è stata vista comparire davvero**: la prima volta macOS chiede il permesso, che spetta all'utente. Si controlla con *Impostazioni → Notifiche → Prova*.
- ☑ 4: icone, nome, copyright e versione controllati nel pacchetto per Mac; installer di Windows in italiano (compilato in CI, mai visto a mano).
- ☑ 5: ogni voce di `UI_SPEC.md` §12 c'è, oppure è nell'elenco di quelle non fatte; un test confronta le sezioni con l'indice della ricerca. Esportazione e importazione provate nei test.
- ☑ 6.

Aggiunti su richiesta dell'utente: collegamento guidato con Claude, niente limiti al minuto per gli agenti, Home fissa, colori delle categorie, app per Mac compilata in locale e solo per Apple Silicon.

### Limiti noti

- **Mai provati con account veri** dall'autore del codice: Google Calendar, contatti e Meet, iCloud, Politecnico studenti. I criteri aperti delle fasi 2–5 sono quasi tutti qui.
- **Claude**: la prova usa la configurazione scritta da Flymail e un client MCP che si comporta come Claude; `claude` legge la voce, ma una conversazione vera spetta all'utente.
- **Windows** è compilato e avviato solo in CI. Lì `mailto:` non è disponibile.
- **macOS** chiede la password dopo ogni aggiornamento, e «Apri comunque» alla prima installazione: serve un account Apple Developer (99 $ l'anno) per evitarlo.
- **Mac Intel** non più supportati dalla 0.7.0: chi ha la 0.6.0 su un Mac Intel non riceve aggiornamenti.
- Sul computer la posta nuova arriva solo con Flymail aperto (anche senza finestra).
- Controllo vocale: alcuni pulsanti hanno un nome accessibile diverso dal testo visibile (eventi, conversazioni, scorciatoie).
- Alice Mail (TIM) rifiuta l'IMAP fuori dalla rete TIM.
- Impostazioni previste e non fatte: elenco in `UI_SPEC.md` §12.

### Prossimi passi

1. Prove con gli account veri e con Claude, seguendo i criteri ◐ di ogni fase.
2. Android su un telefono vero, e lo scambio tra due dispositivi.
3. Sostituire `chrono` e `chrono-tz`, non più mantenute (`cargo audit`: nessuna vulnerabilità nota).
4. Se l'app viene distribuita ad altri: firma e notarizzazione Apple, e la scelta di una licenza.

---

## Fase 8 — Android ◐

Decisa dall'utente il 2026-12-25, avviata con il suo via libera il 26. Telefono di riferimento: Pixel 10 Pro (ARM a 64 bit). Come funziona e come si installa: [ANDROID.md](ANDROID.md).

**Obiettivo**: le stesse funzioni e lo stesso aspetto del desktop, ottimizzati per il touch, in un APK installato a mano (niente Play Store).

**Criteri di accettazione**
1. L'APK firmato si installa sul Pixel 10 Pro e si aggiorna senza perdere dati e accessi.
2. Google, iCloud e IMAP (compresa la modalità legacy) funzionano dal telefono, con database cifrato e segreti nel Keystore.
3. Ogni funzione del desktop è presente e usabile con il touch, salvo agenti, scorciatoie e avvio con il sistema.
4. Le notifiche di nuova posta arrivano con l'app chiusa, nella modalità scelta.
5. Le versioni macOS e Windows continuano a funzionare come prima.

**Stato al 2026-12-26** (0.8.0), provato con l'APK di release su un emulatore con Android 16 e un server IMAP/SMTP locale
- ◐ 1: installato e reinstallato sopra senza perdere account e posta. L'aggiornamento scaricato dall'app si potrà provare solo dalla prossima versione. **Mai installato su un telefono vero.**
- ◐ 2: IMAP e SMTP in modalità legacy, database cifrato e segreti nel Keystore. **Google e iCloud non provati dal telefono.**
- ☑ 3: lista, gesti, selezione, lettore, allegati (apri, condividi, salva), scrittura e invio, calendario, contatti, Home, impostazioni, tema scuro, `mailto:` e *Condividi*. Calendario e contatti visti senza dati veri.
- ☑ 4: avviso in circa 3 secondi con la connessione sempre attiva; con l'app tolta dalla memoria arriva al controllo periodico. *Archivia* ed *Elimina* dall'avviso arrivano al server anche ad app chiusa.
- ☑ 5: stessi test di prima sul Mac; Windows compilato e avviato in CI.

**Dispositivi uguali** (richiesta dell'utente): preferenze, firme, modelli, «Ricorda dopo», regole e aspetto degli account passano, cifrati, da una cartella di un account ([ARCHITECTURE.md](ARCHITECTURE.md) §4.9). Provato azzerando il telefono e ricollegandolo con il codice, e con un codice QR davanti alla fotocamera. **Non provato tra due dispositivi veri né attraverso Gmail o iCloud.**

**0.9.0** (2026-12-26), dopo la prima prova dell'utente sul suo telefono
- Immagini nei messaggi: su Android chiedevano un indirizzo che la WebView non conosce, quindi non si vedevano **mai**. Su tutti i sistemi mancavano gli sfondi, gli indirizzi `//…` e le immagini scambiate per tracciatori. Nuova opzione *Blocca i tracciatori*.
- Bozze: il numero contava solo quelle scritte su quel dispositivo; ora sono quelle degli account.
- Android: controllo della posta da ogni minuto a ogni ora senza notifica fissa, menu fuori dalla barra di stato, Home a destra.
- Icona: una busta.

**0.10.0** (2026-12-28), seconda serie di richieste dopo l'uso sul telefono, provata su un emulatore con Android 16
- Avvisi con l'avatar di chi scrive e il colore dell'account (linea o anello, a scelta), un gruppo per account, *Elimina* prima di *Archivia* ovunque.
- Copia del testo dai messaggi (il menu di Android spariva perché il fuoco tornava alla pagina), menu dei link con *Apri*, *Copia*, *Condividi*.
- Nessuna pagina delle impostazioni è più larga dello schermo (misurate tutte a 360 px); barre degli strumenti che scorrono da sole.
- Novità di ogni versione in Aggiornamenti, da `CHANGELOG.md`, e avviso dopo un aggiornamento.

**0.11.0** (2026-12-31), richieste dell'utente e funzioni scelte insieme
- Eventi su più giorni o oltre la mezzanotte: l'ora di inizio solo nel giorno in cui cominciano, poi solo la fine.
- Le correzioni di categoria e di spam insegnano, si vedono e si tolgono nelle impostazioni, e si annullano.
- Nuove: disiscrizione dalle liste, *Segna tutte come lette*, avviso se nessuno risponde, *Duplica* per gli eventi.

**0.13.0** (2026-12-31), richieste dell'utente e quattro funzioni scelte insieme
- Claude Code non rispondeva su un altro Mac: con `verbose` attivo la risposta ha un'altra forma, e le versioni più vecchie non conoscono `--safe-mode`. Ora si leggono tutte e gli errori dicono che cosa è successo. Il caso esatto di quel Mac è da confermare.
- Comandi all'AI con tre livelli di autonomia, provati con Claude vero su dati finti (evento con Meet e invito in 7 secondi). Gemini Nano nei comandi non è provato: sull'emulatore non c'è.
- Eventi nelle mail, risposte pronte, traduzione, punto della giornata.
- Impostazioni uguali ovunque, lettore e composizione rivisti, sfondi, toni e animazioni.

### Limiti noti della 0.8.0

- Tra i dispositivi non passano password, token, invii programmati e agenti: ogni account va collegato una volta su ognuno.
- Un invio programmato parte solo dal dispositivo che lo ha programmato.
- In Gmail, sul sito, i messaggi di servizio di Flymail si vedono in *Tutti i messaggi*: in Flymail no.
- Con il telefono fermo Android dà alle app la rete per pochi secondi: senza togliere i limiti di batteria un controllo può andare a vuoto.

---

## Registro di avanzamento

| Data | Fase | Nota |
|---|---|---|
| 2026-12-20 | 0 | Documenti di progetto scritti; prove TLS su TimMail e PoliTo studenti. In attesa di approvazione. |
| 2026-12-20 | 0 | Revisione 2 su richiesta: isole, Inter + Geist, colori account, swipe, firme per account, modelli, avatar, allegati per tipo, Smart Inbox, impostazioni estese, sezione Calendario. In attesa di approvazione. |
| 2026-12-20 | 0 | Progetto approvato. Inizio fase 1. |
| 2026-12-20 | 1 | CI verde su macOS e Windows. Fase chiusa. |
| 2026-12-20 | 1b | Release 0.1.0 e 0.1.1 pubblicate dalla CI, aggiornamento provato dall'utente. Il Portachiavi chiede la password a ogni aggiornamento (limite del certificato gratuito): segreti riuniti in una sola voce. Barra a icone portata a 88 px per il semaforo di macOS 26. |
| 2026-12-20 | 1 | Scheletro completo: workspace Rust con store SQLCipher e chiave nel portachiavi, app Tauri con CSP e comandi tipizzati, layout a isole con 50.000 thread finti, Impostazioni → Aspetto, CI. Corretto un difetto che avrebbe lasciato la finestra invisibile (`requestAnimationFrame` non scatta in una finestra nascosta). Resta da vedere la CI su Windows. |
| 2026-12-24 | 3 | Tutta la casella via IMAP di Gmail con priorità ai recenti, quota rispettata, avvisi di errore solo dopo tre tentativi. Aggiunta account generica (Google, iCloud, IMAP). Scrittura, bozze, firme, modelli, azioni con annulla, swipe e scorciatoie. Release costruite in parallelo e solo build, su richiesta dell'utente: i test completi si eseguono sul Mac prima del push. Restano le prove con Gmail vero. |
| 2026-12-24 | 3 | 0.3.1: correzioni chieste dall'utente dopo la prova della 0.3.0 e "Ricorda dopo". |
| 2026-12-25 | 5 | 0.5.0: calendario, contatti, inviti, comandi con `Mod K`, Home, immagini e ordine degli account. Le prove nell'app vera hanno trovato e corretto un difetto: la risposta a un invito fuori dal calendario non veniva ricordata. Restano le prove con Google e iCloud veri. |
| 2026-12-25 | 6 | 0.6.0: server MCP (HTTP e stdio), profili, approvazioni, attività, più le correzioni chieste dopo la 0.5.0. La prova nell'app vera ha trovato un difetto: un argomento scritto male veniva ignorato e partiva un messaggio vuoto; ora è un errore. Restano Claude Desktop e gli account veri. |
| 2026-12-25 | 7 | 0.7.0: collegamento guidato con Claude, Home fissa, colori delle categorie, notifiche, avvio automatico, `mailto:`, ricerca, esportazione e importazione delle impostazioni, misure e accessibilità. L'app per Mac si compila in locale (4 minuti la prima volta), solo Apple Silicon. |
| 2026-12-26 | 8 | 0.8.0: Persone come categoria, sfondi in tutta l'app, Home senza limiti; dispositivi uguali attraverso un account dell'utente, cifrati; app per Android. Le prove sull'emulatore hanno trovato tre difetti che la compilazione non segnala: classi tolte da R8 (app chiusa all'avvio), il lettore di codici QR di Google che non partiva (ora è ZXing, incluso nell'app) e il guscio del telefono senza gli ascoltatori degli eventi. |
| 2026-12-26 | 8 | 0.9.0: correzioni chieste dopo la prova sul telefono vero (immagini, bozze, frequenza dei controlli, menu, icona). |
| 2026-12-28 | 8 | 0.10.0: avvisi con avatar e colore dell'account, copia e link nei messaggi, impostazioni e barre che non allargano la pagina, novità delle versioni. |
| 2026-12-31 | 8 | 0.11.0: orari degli eventi su più giorni, l'app impara dalle correzioni, disiscrizione, tutto letto, avviso se nessuno risponde, duplica evento. |
| 2026-12-31 | 8 | 0.12.0: riassunti e scrittura con l'AI, calendario del telefono rifatto, finestra di disiscrizione, clessidra accanto a Invia, testi non più tagliati. Gemini Nano da provare sul telefono vero. |
| 2026-12-31 | 8 | 0.13.0: comandi all'AI da `Mod K`, eventi nelle mail, risposta di Claude Code letta in ogni forma, impostazioni uguali su ogni piattaforma, sfondi e tono delle finestre, un clic per chiudere un evento. |
