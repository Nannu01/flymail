# Flymail — Android

La stessa app, in un APK che si installa a mano: stesso motore in Rust, stesso database cifrato, stessa interfaccia disposta per un telefono. Serve Android 10 o successivo su un processore ARM a 64 bit (provata su un emulatore con Android 16; telefono di riferimento: Pixel 10 Pro).

## 1. Installare

1. Dal telefono, apri la pagina delle [release](https://github.com/Nannu01/flymail/releases) con l'accesso a GitHub fatto e scarica `Flymail_X.Y.Z_android.apk`. In alternativa scaricalo sul computer e passalo al telefono.
2. Aprilo. La prima volta Android chiede di **consentire l'installazione da questa origine**, e Play Protect può avvisare che non conosce lo sviluppatore: _Altri dettagli → Installa comunque_.
3. Le versioni dopo si installano da _Impostazioni → Aggiornamenti_: Flymail scarica il pacchetto, ne controlla la firma e lo passa ad Android, che chiede conferma. Dati e accessi restano.

## 2. Collegare al computer

1. Sul computer: _Impostazioni → Dispositivi_, attiva la sincronizzazione scegliendo l'account che terrà i dati, poi **Collega il telefono → Mostra il codice QR**.
2. Sul telefono: _Aggiungi account → Inquadra il codice_.
3. Accedi all'account che compare. Arrivano da soli preferenze, firme, modelli, «Ricorda dopo» e l'elenco degli altri account, ai quali resta da fare l'accesso.

Il codice porta il codice di sincronizzazione, il client Google e il token degli aggiornamenti; mai una password ([SECURITY.md](SECURITY.md#2-gestione-dei-segreti), §2.4). Senza computer si aggiunge un account come al solito.

## 3. Differenze dal computer

| Sul computer | Sul telefono |
|---|---|
| tre isole affiancate | una schermata alla volta, sezioni in basso, cartelle nel menu laterale |
| passaggio del mouse, clic destro | pressione lunga per selezionare, scorrimento sulle righe; pressione lunga su un link per vedere dove porta |
| `Mod K` | lo stesso elenco, dalla lente della ricerca |
| Portachiavi | Android Keystore |
| aiuto dell'AI con Claude Code | aiuto dell'AI con Gemini Nano, se il telefono lo ha (Pixel 10 Pro sì; non sull'emulatore), oppure con il Claude di un computer acceso con Flymail aperta: _Impostazioni → AI → Usa il Claude del computer_ |
| agenti (MCP), scorciatoie, avvio con il sistema | non ci sono |
| — | _Condividi_ e `mailto:` da altre app, azioni nelle notifiche |

## 4. Posta con l'app chiusa

Android decide quando un'app può lavorare. Flymail offre tre livelli, in _Impostazioni → Telefono_:

- **Di norma**: un controllo ogni 5 minuti, senza notifiche fisse. L'intervallo si sceglie, da 1 minuto a un'ora. `WorkManager` non scende sotto i 15 minuti: per intervalli più brevi una sveglia (`LookReceiver`) fa un controllo di pochi secondi della sola posta, e il giro completo (invii, calendari, dispositivi) resta ogni 15. Le sveglie suonano anche con il telefono fermo, ma lì Android concede la rete per pochi secondi: su una connessione lenta un controllo può andare a vuoto.
- **Senza limiti di batteria**: anche con il telefono fermo la rete resta disponibile. Consigliato con gli intervalli brevi.
- **Connessione sempre attiva**: un servizio in primo piano tiene aperta la connessione e la posta arriva in pochi secondi. Android pretende una notifica fissa, e la batteria ne risente un poco.

Promemoria degli eventi e «Ricorda dopo» usano sveglie esatte, quindi arrivano puntuali in ogni caso. Un messaggio in attesa di partire (_annulla invio_) parte anche se si esce subito dall'app.

**Aspetto degli avvisi della posta.** I due stili usano due forme diverse di notifica, perché Android decide molto da sé:

- _Linea_: contenuto disegnato da noi (`res/layout/notice_line.xml`). È l'unico modo di avere un colore accanto al nome: Android 16 toglie i colori da tutti i titoli. Con più avvisi l'avatar è a sinistra; con uno solo a sinistra c'è il segno di Flymail e l'avatar è a destra.
- _Anello_: una «conversazione» (`MessagingStyle` con una scorciatoia per ogni mittente e account). L'avatar è sempre a sinistra. In Android questi avvisi stanno tra le conversazioni.

In entrambi c'è un gruppo per account. Un elenco senza gruppi non è possibile: Android 16 raccoglie da sé gli avvisi della stessa app. A gruppo chiuso le righe sono di Android, quindi la linea si vede aprendolo.

## 5. Com'è fatta

- **`src-tauri/gen/android`**: il progetto Kotlin. Sta nel repository perché contiene codice nostro, non solo quello generato da Tauri.

  | File | Compito |
  |---|---|
  | `FlymailApp`, `Native` | caricano la libreria Rust, anche senza finestra |
  | `Host` | le funzioni che Rust chiede ad Android |
  | `MainActivity`, `Phone` | finestra, tasto indietro, barre di sistema, fotocamera, permessi |
  | `Secrets` | segreti cifrati con una chiave del Keystore |
  | `Notices`, `ActReceiver` | notifiche e loro pulsanti |
  | `Work`, `LookReceiver`, `AlarmReceiver`, `StartReceiver`, `AlwaysOn` | lavoro in sottofondo, sveglie, riavvio |
  | `Files` | allegati: salvare in Download, aprire, condividere |

- **`crates/android`**: il ponte da Rust a `Host` (JNI), con JSON in entrata e in uscita.
- **`src/phone.rs`**: ciò che arriva da Kotlin. **`src/background.rs`**: un giro di posta senza finestra; se l'app è viva lascia fare a lei, così non lavorano mai in due.
- **`src/features/phone`**: il guscio dell'interfaccia; il resto è quello del computer, con la variante `phone:` di Tailwind.
- **R8** toglie il codice che nessuno chiama: ciò che si cerca per nome (JNI, WorkManager) va elencato in `proguard-rules.pro`. Senza, l'app si compila e si chiude all'avvio: ogni release va avviata almeno su un emulatore.

## 6. Compilare

Servono Android Studio (SDK 36, NDK, JDK) e `rustup target add aarch64-linux-android`. `scripts/android-env.sh` imposta l'ambiente.

```bash
scripts/release-android.sh
```

Compila, firma e controlla l'APK (firma, versione, allineamento a 16 KB). `scripts/release-mac.sh --push` lo fa da sé. Per un controllo veloce del codice Rust, da `src-tauri`:

```bash
source ../scripts/android-env.sh && cargo clippy --target aarch64-linux-android --lib -- -D warnings
```

**La chiave** è `~/.flymail-signing/android.keystore`, con la sua password accanto. Android accetta un aggiornamento solo se ha la stessa firma: persa la chiave, bisogna disinstallare l'app e ricominciare. Conservane una copia.
