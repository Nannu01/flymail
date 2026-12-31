# Flymail

Client di posta, calendario e contatti per macOS, Windows e Android, con più account insieme e un server [MCP](docs/MCP.md) per farli gestire anche ad agenti come Claude, con i permessi che scegli tu.

- **Account**: Gmail (accesso Google), iCloud, qualsiasi casella IMAP. Per i server con TLS vecchio c'è una modalità di compatibilità, che vale solo per quell'account.
- **Posta**: casella unificata, categorie (Persone, Comunicazioni, Notifiche, Newsletter), ricerca immediata, gesti, «Ricorda dopo», firme e modelli, annulla invio.
- **Calendario e contatti**: Google, CalDAV e CardDAV, inviti dalla posta, Google Meet.
- **Dispositivi**: preferenze, firme, modelli e promemoria uguali su computer e telefono, cifrati, attraverso un tuo account.
- **Riservatezza**: tutto resta sui tuoi dispositivi, in un database cifrato; password e token solo nel Portachiavi (Windows: Gestione credenziali; Android: Keystore). Nessun server nostro, nessuna telemetria. L'aiuto dell'AI sul telefono usa il modello del telefono; sul computer manda a Claude i testi che servono, solo dopo il tuo permesso e quando lo chiedi tu. Immagini remote e tracciatori sono bloccati.

## Installare

Serve un Mac con **Apple Silicon** (macOS 11 o successivo), Windows 10/11 a 64 bit, oppure un telefono con Android 10 o successivo. I pacchetti sono nelle [release](https://github.com/Nannu01/flymail/releases): il repository è privato, quindi bisogna aver fatto l'accesso a GitHub.

- **Mac**: apri il file `.dmg` e trascina Flymail in Applicazioni. Al primo avvio macOS avvisa che non riconosce lo sviluppatore: vai in _Impostazioni di Sistema → Privacy e sicurezza_ e scegli **Apri comunque**.
- **Windows**: avvia il file `-setup.exe`. Se compare SmartScreen: _Ulteriori informazioni → Esegui comunque_.
- **Android**: scarica e apri il file `_android.apk`, consentendo l'installazione da questa origine. [Guida completa](docs/ANDROID.md).

Le versioni successive si installano da _Impostazioni → Aggiornamenti_, senza perdere dati né accessi. Dopo ogni aggiornamento macOS chiede una volta la password del Mac: scegli **Consenti sempre**.

## Iniziare

1. **Aggiungi un account**: _Impostazioni → Account_. Per Google serve prima un client OAuth personale: [guida passo passo](docs/SETUP_GOOGLE.md). Per iCloud serve una _password specifica per le app_, da [account.apple.com](https://account.apple.com).
2. **Scegli l'aspetto**: tema, colori, Home e disposizione sono in _Impostazioni_; in cima c'è una ricerca che trova ogni voce.
3. **Impara due tasti**: `⌘K` (Windows: `Ctrl K`) apre i comandi, `?` mostra le scorciatoie.
4. **Collega Claude**, se vuoi: _Impostazioni → Agenti (MCP) → Collega Claude_. [Tutto sugli agenti](docs/MCP.md).
5. **Collega il telefono**: _Impostazioni → Dispositivi → Collega il telefono_, poi inquadra il codice da Flymail sul telefono.

## Se qualcosa non va

| Problema                                                 | Che cosa fare                                                                                                                                                    |
| -------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| macOS chiede la password per usare «dev.flymail.desktop» | è il Portachiavi, dopo un aggiornamento: password del Mac e **Consenti sempre**                                                                                  |
| Un account mostra «Ricollega»                            | _Impostazioni → Account → Ricollega_. Se succede ogni 7 giorni, il progetto Google è ancora in stato «Test»: [come pubblicarlo](docs/SETUP_GOOGLE.md)            |
| Il server rifiuta la connessione sicura                  | _Account → Connessione_: la prova dice che cosa accetta il server e propone la modalità di compatibilità                                                         |
| Non arrivano notifiche                                   | _Impostazioni → Notifiche → Prova_. Se non compare niente, riattivale nelle impostazioni del computer                                                            |
| La ricerca non trova un messaggio che c'è                | _Impostazioni → Avanzate → Ricostruisci l'indice di ricerca_                                                                                                     |
| Claude non vede Flymail                                  | chiudi Claude del tutto e riaprilo: legge la configurazione solo quando parte. [Altri casi](docs/MCP.md#9-se-non-si-collega)                                     |
| Altro                                                    | _Avanzate → Registro dettagliato_, ripeti il problema, poi _Cartella dei dati → Apri_: i registri sono in `logs` e non contengono messaggi, indirizzi o password |

## Sviluppo

Servono Rust 1.94, Node 24, pnpm 10 e gli strumenti della riga di comando di Xcode (Windows: Visual Studio Build Tools e Strawberry Perl).

```bash
pnpm install
pnpm tauri dev      # l'app vera, con la sua cartella dati
pnpm dev            # solo l'interfaccia nel browser, con dati finti
```

Per provare senza toccare i propri dati: `FLYMAIL_DATA_DIR=/percorso/vuoto FLYMAIL_KEYCHAIN_SERVICE=dev.flymail.prova pnpm tauri dev`.

Prima di ogni release:

```bash
pnpm lint && pnpm typecheck && pnpm format:check && pnpm test
cd src-tauri && cargo fmt --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace
```

**Pubblicare**: le novità della versione in [CHANGELOG.md](CHANGELOG.md) (le mostrano l'app e la pagina della release, senza la pubblicazione non parte), `scripts/bump-version.sh X.Y.Z`, commit, poi `scripts/release-mac.sh --push`. Le app per Mac e [Android](docs/ANDROID.md#6-compilare) si compilano e si firmano qui, quella per Windows su GitHub, che poi pubblica tutto. Le chiavi di firma stanno in `~/.flymail-signing` ([dettagli](docs/SECURITY.md#7-aggiornamenti-e-distribuzione)): senza una copia al sicuro non si potrebbero più pubblicare aggiornamenti.

## Documenti

[Architettura](docs/ARCHITECTURE.md) · [Modello dei dati](docs/DATA_MODEL.md) · [Sicurezza](docs/SECURITY.md) · [Interfaccia](docs/UI_SPEC.md) · [Agenti (MCP)](docs/MCP.md) · [Android](docs/ANDROID.md) · [Prestazioni](docs/perf/REPORT.md) · [Tabella di marcia e limiti noti](docs/ROADMAP.md)
