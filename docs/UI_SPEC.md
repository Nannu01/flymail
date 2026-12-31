# Flymail — Specifica dell'interfaccia

> Stato: **approvato (fase 0, 2026-12-20)**. Si aggiorna durante lo sviluppo: le decisioni nuove vanno in ARCHITECTURE.md §8.
> I valori dei token sono il punto di partenza: si rifiniscono guardando l'app vera in fase 1.

## 1. Direzione estetica: "isole morbide"

Un client moderno costruito con **shadcn/ui** e icone **Lucide**, organizzato come nello sketch: **tre isole** arrotondate (barra laterale, lista, messaggio aperto) appoggiate su uno sfondo leggermente più scuro, separate da piccoli spazi.

```
╭─ finestra (sfondo "canvas") ───────────────────────────────────────────────────────╮
│ ╭──────────╮ ╭─────────────────────╮ ╭──────────────────────────────────────────╮ │
│ │ barra    │ │ lista               │ │ messaggio aperto                         │ │
│ │ laterale │ │ ◯ ───────           │ │ ◯ ─────────────                          │ │
│ │ ───      │ │   ────              │ │   ──────                                 │ │
│ │ ───      │ │─────────────────────│ │──────────────────────────────────────────│ │
│ │ ───      │ │ ◯ ───────           │ │ ─────────────                            │ │
│ │ ───      │ │   ────              │ │ ───────  ──────                          │ │
│ │ ───      │ │─────────────────────│ │ ───────────────────────                  │ │
│ │          │ │ ◯ ───────           │ │                        ╭────────╮        │ │
│ │          │ │   ────  [▭ ] [▭ ]   │ │                        │  /\/\  │        │ │
│ │          │ │─────────────────────│ │ [▭ ] [▭ ]              ╰────────╯        │ │
│ ╰──────────╯ ╰─────────────────────╯ ╰──────────────────────────────────────────╯ │
╰────────────────────────────────────────────────────────────────────────────────────╯
```

Principi:
- **Superfici pulite e arrotondate**: le isole hanno raggio ampio, bordo sottile e, nel tema chiaro, un'ombra appena percepibile. Niente gradienti, niente colori decorativi.
- **Il colore porta informazioni**: colore dell'account, tipo di file degli allegati, azioni di scorrimento, attività degli agenti.
- **Chiaro/scuro automatico**: il default è "Sistema" e segue il tema del sistema operativo anche mentre l'app è aperta. Chiaro e Scuro restano scelte manuali.
- **Movimento breve e funzionale**: spiega cosa succede (un thread scorre via e la lista si richiude), non decora.

## 2. Design token

Variabili CSS in `src/styles/tokens.css`, mappate sui nomi di shadcn/ui (Tailwind v4, `@theme`). Colori in **OKLCH**, così le varianti (tinte degli account, versione scura, sfondi tenui) si calcolano cambiando un solo parametro.

### 2.1 Colori di base

| Token | Chiaro | Scuro | Uso |
|---|---|---|---|
| `--canvas` | `oklch(0.955 0.003 265)` | `oklch(0.13 0.004 265)` | sfondo della finestra, tra le isole |
| `--island` | `oklch(0.995 0.001 265)` | `oklch(0.185 0.005 265)` | superficie delle isole |
| `--island-raised` | `oklch(1 0 0)` | `oklch(0.215 0.006 265)` | popup, composizione, menu |
| `--foreground` | `oklch(0.21 0.006 265)` | `oklch(0.95 0.003 265)` | testo principale |
| `--muted-foreground` | `oklch(0.52 0.008 265)` | `oklch(0.68 0.008 265)` | anteprime, date, metadati |
| `--border` | `oklch(0.915 0.004 265)` | `oklch(0.27 0.006 265)` | bordi delle isole e divisori |
| `--hover` | `oklch(0.965 0.003 265)` | `oklch(0.235 0.006 265)` | |
| `--selection` | accento al 12% su `--island` | accento al 22% su `--island` | riga selezionata |
| `--primary` (accento) | `oklch(0.55 0.19 260)` | `oklch(0.70 0.15 260)` | default blu; **personalizzabile** in Aspetto |
| `--destructive` | `oklch(0.58 0.21 27)` | `oklch(0.68 0.18 27)` | cestino, elimina |
| `--warning` | `oklch(0.76 0.15 75)` | `oklch(0.80 0.13 75)` | badge Legacy, avvisi |
| `--success` | `oklch(0.62 0.15 155)` | `oklch(0.72 0.13 155)` | archivia, connessione ok |
| `--agent` | `oklch(0.57 0.18 300)` | `oklch(0.72 0.14 300)` | attività degli agenti MCP |

Il contrasto AA (≥ 4.5:1 per il testo normale) è verificato da un test automatico che calcola i rapporti dai token, anche dopo il cambio del colore d'accento (se l'accento scelto non è leggibile, l'app ne scurisce/schiarisce la luminosità).

### 2.2 Colori degli account

Ogni account ha un **nome** e un **colore** scelti dall'utente (procedura guidata e *Impostazioni → Account*).

- **Tavolozza di 12 colori** decisi, che cambiano sia per tinta sia per luminosità così non si confondono nemmeno in una striscia sottile (revisione dell'utente, 2026-12-24): Blu, Indaco, Viola, Fucsia, Rosa, Rosso, Arancio, Giallo, Lime, Verde, Acqua, Ardesia. Hanno valori diversi nei due temi; un test controlla la distanza minima fra ogni coppia. Per i nuovi account si propongono prima i più lontani fra loro: Blu, Rosso, Verde, Giallo…
- **Colore personalizzato** con tinta, saturazione, luminosità e codice esadecimale; resta in un intervallo leggibile (il nero diventa un grigio scuro) e l'app ne ricava le varianti per il tema scuro e lo sfondo tenue.
- Nella barra laterale le cartelle della **posta unificata** hanno ognuna il suo colore: accento Posta in arrivo, giallo Speciali, rosa Bozze, azzurro Inviati, verde Archivio, blu Tutti i messaggi, rosso Spam e Cestino, viola Ricorda dopo. Quelle di un account usano solo il colore dell'account.
- Dove si vede: accanto a ogni messaggio nella **posta unificata** (vedi §4.1), nella barra laterale, nel selettore "Da" della composizione, negli eventi del calendario (se il calendario non ha un colore proprio) e nelle notifiche.

### 2.3 Tipografia

Font **inclusi nel bundle** (licenza OFL, nessun CDN):

| Ruolo | Font | Uso |
|---|---|---|
| Interfaccia e testo | **Inter** (variabile) | liste, menu, impostazioni, corpo delle email in testo semplice; ottimo a 13 px, cifre tabellari per date e contatori |
| Titoli | **Geist** (variabile) | oggetto nel pannello di lettura, titoli di sezione, intestazioni del calendario, numeri grandi |
| Monospazio | **Geist Mono** | diagnostica TLS, impronte, token, snippet di configurazione |

Scala (px / interlinea): 11/16, 12/16, **13/20 (base)**, 14/22 (corpo email), 16/24, 20/28 (Geist), 24/32 (Geist, oggetto), 30/38 (Geist, titoli di vista). Pesi: 400, 500, 600. Il corpo HTML delle email mantiene i suoi stili, con 14 px di default se non ne dichiara.

### 2.4 Forme, spazi, profondità

| Elemento | Raggio |
|---|---|
| Isole | 16 px |
| Popup, composizione, dialog | 16 px |
| Card (allegati, eventi), input, pulsanti | 10 px |
| Righe della lista (selezione/hover) | 10 px, con 6 px di margine interno all'isola |
| Avatar persone | cerchio · avatar aziende/brand: 10 px (quadrato arrotondato) |
| Chip, badge, pillole | completo |

- Griglia di **4 px**; **8 px di spazio** tra le isole e tra isole e bordo finestra.
- Ombre: isole `0 1px 2px oklch(0.2 0.01 265 / 0.06)` solo nel chiaro; elementi fluttuanti `0 12px 32px -12px oklch(0.2 0.02 265 / 0.25)`. Nel tema scuro si usano bordi più che ombre.

### 2.5 Movimento

Libreria **Motion**. Durate 120–220 ms, easing `cubic-bezier(0.2, 0.8, 0.2, 1)`, molle smorzate per popup e swipe. Con `prefers-reduced-motion` (o l'opzione "Riduci animazioni") diventano dissolvenze immediate.

| Momento | Animazione |
|---|---|
| Archivia/cestina | la riga esce nel verso dell'azione e la lista si richiude (180 ms); la selezione passa al thread successivo |
| Swipe | sfondo colorato che si rivela sotto la riga; al superamento della soglia "lunga" l'icona cambia con un piccolo scatto di scala |
| Cambio messaggio aperto | il nuovo compare in dissolvenza (120 ms); il precedente sparisce subito |
| Composizione | il popup cresce dal pulsante "Scrivi"; schermo intero con transizione di layout |
| Nuovi messaggi | compaiono con una dissolvenza; se stai scorrendo, la lista non salta: compare "3 nuovi ↑" |
| Agente attivo | il puntino `--agent` pulsa lentamente |
| Cambio di sezione | la sezione sale di 10 px; il fondo della scheda scivola sotto quella nuova e la sua icona rimbalza. Solo spostamento, niente dissolvenza: sotto un elemento trasparente la sfocatura delle isole lampeggia |
| Home | i riquadri salgono uno dopo l'altro; lo sfondo si muove piano e le stelle brillano |
| AI | bordo in sfumatura che gira mentre lavora, riflesso sui pulsanti, scintille |
| Pulsanti | si stringono appena quando si premono |

*Riduci animazioni* e la preferenza del sistema valgono anche per Motion (`MotionConfig`).

## 3. Struttura e navigazione

### 3.1 Sezioni principali

La barra laterale ha in alto le sezioni dell'app, separate e con il proprio layout:

| Sezione | Icona | Contenuto |
|---|---|---|
| **Dispositivi** | attiva e scegli l'account che tiene i dati, nome di questo dispositivo, codice QR per il telefono, codice da scrivere, dispositivi collegati, account presenti altrove, cambia il codice, disattiva |
| **Home** | `House` | ciò che conta oggi (§10.1); si può nascondere e può essere la schermata d'avvio |
| **Posta** | `Mail` | tre isole: barra laterale, lista, messaggio |
| **Calendario** | `CalendarDays` | calendari sincronizzati (Google, iCloud, CalDAV) da vedere e modificare (§10) |
| **Contatti** | `BookUser` | rubrica unificata (§11) |

In fondo alla barra: stato di sync, indicatore agente, **Impostazioni**.

### 3.2 Barra laterale (isola sinistra)

- **Larga** (232 px): sezioni in alto, pulsante **Scrivi**, poi per la Posta: *Posta unificata* (In arrivo, Speciali, Bozze, Inviati, Archivio, Cestino), quindi ogni account con il suo **colore e nome**, cartelle/etichette e contatori. La cartella aperta prende il colore d'accento nella posta unificata e quello dell'account nelle sue; il rosa delle Bozze vale nella Home e altrove, non qui. Accanto a Bozze c'è quante sono: quelle sul server più quelle non ancora salvate lì. Badge "Legacy" sugli account in modalità compatibilità.
- **Comprimibile in sole icone** (88 px: su macOS 26 il semaforo occupa 59 px e resta centrato nella colonna, a circa 14 px dai due bordi) con `Mod \`, con il pulsante in cima o trascinando il bordo. In modalità icone: sezioni, Scrivi, In arrivo unificata, un'icona per account (cerchio con il colore e l'iniziale del nome, contatore come badge), Impostazioni. Tooltip con il nome completo.
- L'icona della cartella aperta prende il **colore d'accento** nella posta unificata e il **colore dell'account** nelle sue cartelle. Gli account si aggiungono da *Impostazioni → Account*, non dalla barra.
- Accanto al nome di ogni account c'è la sua **immagine**: quella del profilo di Google o iCloud, un'icona, una foto scelta dall'utente o l'iniziale (*Impostazioni → Account*). Il bordo resta nel colore dell'account.
- Gli **account si riordinano** trascinandoli in *Impostazioni → Account* (o con le frecce della tastiera); l'ordine vale ovunque.
- Nelle sezioni Calendario e Contatti sotto *Scrivi* ci sono il mini-mese con i calendari, oppure le rubriche.

### 3.3 Barra del titolo

- macOS: `titleBarStyle: Overlay`; i semafori stanno nell'isola laterale, la fascia superiore della finestra è trascinabile.
- Windows: barra nativa in fase 1; barra integrata con effetto Mica valutata in fase 7.

### 3.4 Dimensioni

Lista 300–520 px (default 380), messaggio flessibile. Sotto i 1000 px di larghezza la barra laterale si comprime da sola in icone; sotto i 760 px il messaggio aperto sostituisce la lista (navigazione a due livelli). Opzione per il pannello di lettura **a destra**, **sotto** o **nessuno** (apri a pagina intera).

## 4. Lista dei messaggi (isola centrale)

### 4.1 Riga

```
┌────────────────────────────────────────────────────┐
▌ ╭──╮ ● Mario Rossi, Anna  (3)               10:42  │  ← nome in grassetto e puntino blu se non letto
▌ │MR│   Esame di Reti: date appello        📎 ⭐    │  ← oggetto
▌ ╰──╯   Gentili studenti, le date dell'appello…    │  ← anteprima (0–2 righe, configurabile)
▌        [▤ Calendario.pdf] [▦ Voti.xlsx] +1        │  ← chip allegati (come nello sketch)
└────────────────────────────────────────────────────┘
▲ striscia di 4 px nel colore dell'account (solo nelle viste con più account)
```

- **Avatar** del mittente a sinistra (§7): **sempre tondo**, per persone, aziende e iniziali (richiesta dell'utente); i loghi quadrati sono rimpiccioliti quanto basta per stare nel cerchio.
- **Colore dell'account**: striscia verticale sul bordo sinistro della riga. In alternativa, puntino accanto all'ora o anello attorno all'avatar (*Aspetto → Indicatore account*).
- **Non letto**: puntino nel colore d'accento prima del nome + grassetto. Mai solo colore.
- **Chip allegati**: fino a 2 con icona colorata per tipo (§6) e nome troncato al centro, poi "+N". Le immagini mostrano una micro-miniatura.
- Icone di stato: allegato, speciale, invito di calendario, bozza in corso, risposta inviata.
- **Azioni al passaggio del mouse** a destra: archivia, cestina, ricorda dopo, letto/non letto, speciale. Qui, nella barra del messaggio aperto e in quella di selezione, l'icona si colora sotto il puntatore: **verde** archivia, **rosso** cestina, **marrone** spam (mai rosso: si confonderebbe con il cestino), **giallo** speciale, **viola** ricorda dopo, **arancione** sposta ed etichetta, **accento** tutte le altre. Sul telefono, dove non c'è il puntatore, le icone del messaggio aperto sono sempre colorate; indietro e il menu restano neutri.
- In Bozze e Inviati non compaiono Archivia e Spam, che lì non avrebbero effetto.
- Altezze fisse per densità (comoda 84 px con chip, 72 px senza; compatta 40 px su una riga), così la virtualizzazione resta semplice e lo scorrimento fluido.
- **Aggiornare**: scorrendo oltre l'inizio della lista compare l'indicatore; al rilascio si controllano solo gli account della vista (tutti in quella unificata, uno solo in una sua casella).
- Selezione multipla: `x`, `Mod`+clic, `Shift`+clic. Con più elementi selezionati, l'intestazione dell'isola diventa la **barra delle azioni di massa**.

### 4.2 Smart Inbox: categorie

La posta in arrivo (unificata o di un account) può essere divisa in **categorie**, come in Spark:

| Categoria | Icona | Cosa contiene |
|---|---|---|
| **Persone** | `User`, accento | messaggi scritti da persone: mittenti in rubrica, persone a cui hai scritto, messaggi senza segnali di invio automatico |
| **Comunicazioni** | `Megaphone`, arancione | comunicazioni di gruppo e istituzionali: mailing list, avvisi dell'università o dell'azienda, messaggi a molti destinatari che non sono pubblicità |
| **Notifiche** | `Bell`, verde | messaggi automatici e transazionali: ordini, spedizioni, codici e avvisi di sicurezza, ricevute, notifiche di servizi e social |
| **Newsletter** | `Newspaper`, indaco | newsletter e promozioni (iscrizioni con link di disiscrizione) |
| **Lette** | `MailOpen` | gruppo in fondo con **tutti** i messaggi già letti, senza limite: si caricano scorrendo (attivabile) |

**Colori**: ogni sezione è un riquadro con l'intestazione tinta del colore della categoria, che resta in cima mentre la sezione scorre. I colori sono pieni, senza trasparenza sfocata: rallenterebbe lo scorrimento. Valgono ovunque compaia la categoria: sezioni, schede, badge, menu, Home, impostazioni.

**Come si classifica** (in locale, nessun servizio esterno; dettagli in [ARCHITECTURE.md](ARCHITECTURE.md#47-classificatore-smart-inbox)): regole dell'utente → categorie di Gmail se disponibili → intestazioni (`List-Unsubscribe`, `List-Id`, `Precedence`, `Auto-Submitted`, mittenti `noreply`) → rubrica e storico degli invii.

**Presentazione** (in *Impostazioni → Posta in arrivo*):
- **A sezioni** (default): l'isola mostra le categorie una sotto l'altra, ognuna con intestazione (icona, nome, numero di non letti), i 5 messaggi più recenti (numero configurabile) e "Mostra tutti". Le sezioni si comprimono.
- **A schede**: chip in cima alla lista (*Tutte · Persone · Comunicazioni · Notifiche · Newsletter*) che filtrano.
- **Classica**: lista cronologica unica, con la categoria come piccolo badge.

**Correggere una categoria**: clic destro o trascinamento su una sezione → *Newsletter* → "Questo e i prossimi simili", "Solo questo messaggio" o "Sempre per questo mittente / dominio". *Cambia categoria…*, i gesti e `Mod K` partono da "Questo e i prossimi simili". Regole e correzioni imparate si vedono e si tolgono in *Impostazioni → Posta in arrivo*. Passando sulla categoria di un messaggio aperto si legge perché è lì. Il messaggio di conferma ha *Annulla*, che toglie anche ciò che la correzione ha insegnato.

**Segna tutte come lette** (`CheckCheck`): nell'intestazione di ogni sezione con messaggi da leggere, in quella della lista (per la categoria o la cartella mostrata) e in `Mod K`. Da 20 conversazioni in su chiede conferma, e si può annullare.

### 4.3 Azioni di scorrimento (swipe)

Ogni riga supporta **quattro azioni configurabili**: scorrimento **corto** e **lungo**, verso **destra** e verso **sinistra**.

```
 ← lungo        ← corto          riga           corto →        lungo →
[🗑 Cestina] [📦 Archivia]  │ ◯ Mario Rossi … │  [✉ Letto]   [⭐ Speciale]
```

| Slot | Default | Colore |
|---|---|---|
| Destra corto | Letto / non letto | accento |
| Destra lungo | Speciale (contrassegna) | ambra |
| Sinistra corto | Archivia | verde |
| Sinistra lungo | Cestina | rosso |

Le altre azioni hanno il colore che hanno nel resto dell'app: Spam marrone, *Sposta in…*, *Etichetta…* e *Cambia categoria…* arancione, *Ricorda dopo…* viola.

Azioni disponibili per ogni slot: *Nessuna, Letto/non letto, Archivia, Cestina, Speciale, Sposta in…, Etichetta… (Gmail), Spam, Cambia categoria…, Ricorda dopo…*.

Comportamento:
- **Soglie**: corto oltre 72 px (o ~20% della larghezza), lungo oltre il 55% della larghezza; sensibilità regolabile.
- **Feedback**: sotto la riga si rivela lo sfondo nel colore dell'azione con la sua icona Lucide e l'etichetta; passando alla soglia lunga cambiano colore e icona con uno scatto.
- **Finché le dita sono sul trackpad non parte nulla**, anche restando fermi oltre la soglia. Su macOS l'inizio e la fine del gesto arrivano da AppKit (`crates/trackpad`) e l'inerzia viene ignorata; dove il sistema non lo dice (Windows) vale una pausa di 450 ms.
- **Ripensamento**: tornando indietro di 16 px l'azione si annulla. Per riarmarla serve un nuovo movimento deciso in avanti (almeno 40 px) oltre la soglia.
- **Rilascio**: le azioni che tolgono la riga (archivia, cestina, sposta) la fanno uscire; quelle che la cambiano (letto, speciale) la riportano al suo posto. Per le azioni distruttive compare il toast "Annulla".
- **Input**: trackpad (scorrimento orizzontale a due dita su macOS e sui touchpad di precisione Windows), touch screen e, opzionalmente, trascinamento con il mouse (spento di default per non confliggere con il trascinamento verso le cartelle). Se il gesto parte più verticale che orizzontale, è uno scroll normale.
- Gli stessi swipe valgono nelle sezioni della Smart Inbox e nei risultati di ricerca.

### 4.4 Ricorda dopo

Toglie una conversazione dalla posta in arrivo fino al momento scelto: *Tra due ore, Stasera, Domani mattina, Nel fine settimana, Lunedì mattina, Tra una settimana* oppure una data e un'ora. Si trova fra le azioni della riga, nel menu contestuale, nel messaggio aperto, nella selezione multipla, fra gli swipe e con il tasto `b`.

- Le conversazioni in attesa stanno in **Da ricordare**, sotto *Posta in arrivo*, che compare solo quando ce ne sono; ogni riga dice quando torna.
- All'ora scelta la conversazione torna **in cima** alla posta in arrivo, **non letta**, con un orologio accanto alla data e un avviso con "Apri". Se l'app era chiusa succede all'avvio successivo.
- Una nuova risposta di qualcun altro la riporta subito. Archiviarla, cestinarla o spostarla toglie il promemoria.
- Il promemoria vive **solo in questa app**: Gmail e IMAP non offrono un modo per impostarlo, quindi sul telefono e nel sito la conversazione resta nella posta in arrivo.

**Avvisami se non rispondono** (`Hourglass`, nella barra della finestra di scrittura): entro un giorno, 3 giorni, una o due settimane dall'invio. La conversazione resta dov'è, con una clessidra, e compare in *Da ricordare*. Se nessuno risponde torna in cima alla posta in arrivo con *Nessuna risposta* e un avviso; una risposta vera toglie il promemoria, una automatica no.

## 5. Messaggio aperto (isola destra)

Come nello sketch, dall'alto in basso:

1. **Barra azioni** (icone con tooltip), in gruppi separati da divisori verticali: Cestina, Archivia, Ricorda dopo | Sposta, Etichetta, Letto/non letto, Speciale | **Rispondi, Rispondi a tutti, Inoltra**; a destra Altro (spam, in marrone, e cambia categoria, in arancione). Sul telefono le stesse azioni in alto, tranne le tre di risposta che stanno in basso (§19).
2. **Oggetto** in Geist 24 px, sotto: badge account (colore + nome), etichette, categoria e, per le liste, **Disiscriviti** (`MailMinus`; mai nello spam e nel cestino): apre una finestra che mostra i passaggi (una richiesta al sito, un messaggio alla lista o una pagina nel browser), poi l'avanzamento, con qualche secondo per ripensarci, e l'esito. I toni sono rossi, perché toglie qualcosa.
3. **Messaggi del thread** impilati: ognuno ha un'intestazione con **avatar** (40 px), nome, indirizzo al passaggio del mouse, destinatari ("a me, Anna e altri 2"), data relativa e **Riassumi** (`Sparkles`); i messaggi vecchi sono compressi in una riga, gli ultimi e i non letti espansi.
   Il **riassunto** sta in un riquadro con la sfumatura dell'AI tra l'intestazione e il corpo: una frase e pochi punti, copia, rifai, chiudi. Accanto a *Riassumi*, un menu con *Traduci* e *Chiedi altro*. Nessun riquadro dice quale modello risponde.
   Le **card** dell'AI hanno colore, icona e disposizione della loro tipologia, e sono larghe quanto il corpo del messaggio: un viaggio ha orari, tratta e posto; un soggiorno arrivo e partenza; una consegna il giorno e l'ordine; un pagamento importo, metodo e ricevuta; il resto data, ora e luogo. Ogni dettaglio ha l'icona di ciò che dice (binario, carrozza, posto, gate…). *Metti in calendario*, *Modifica prima*, una croce per scartarle. Se un messaggio sembra contenerne una e non si è ancora guardato, c'è un pulsante per cercarla.
   Le tipologie, per gruppi:

   | Gruppo | Tipologie |
   |---|---|
   | **Da fare** | Task (qualcosa da fare, controllare, consegnare), Scadenza |
   | **Spese** | Da pagare (`Wallet`: bollette, avvisi), Pagamento (`ReceiptEuro`: già pagato, è la ricevuta) |
   | **Consegne** | Consegna (un pacco), Delivery (`Hamburger`, giallo: cibo e spesa a casa) |
   | **Biglietti** | Treno, Volo, Autobus, Traghetto, Spettacolo, Cinema, Sport |
   | **Prenotazioni** | Soggiorno, Ristorante, Auto |
   | **Impegni** | Esame, Lezione, Incontro, Visita, Evento |

   Il nome della tipologia è un menu, **Che cos'è davvero?**: la si corregge e l'AI ne tiene conto per le mail simili. Task, scadenze e cose da pagare si segnano come fatte o pagate (*Da pagare* diventa *Pagamento*) e si riaprono. Con l'aggiunta automatica un task entra nel calendario solo se ha una data; una delivery mai.
   Sotto l'ultimo messaggio di una persona, **Risposte pronte**: tre proposte brevi che aprono la composizione già scritta.
4. **Corpo** nell'iframe sicuro, che si adatta all'altezza del contenuto; nel tema scuro sfondi chiari e testi scuri vengono adattati, con un pulsante per vedere i colori originali; avviso "Immagini bloccate · Carica · Sempre da questo mittente".
5. **Allegati** in fondo al messaggio (§6): immagini come miniature, gli altri file come card, con "Salva tutti". Sotto gli allegati non c'è nient'altro: le azioni di risposta stanno solo nella barra in alto (revisione dell'utente, 2026-12-20).

Gli **inviti di calendario** mostrano sopra il testo una card con data, ora, luogo, chi invita (nome **e indirizzo**: il nome lo scrive chi manda) e *Sì · Forse · No*, più gli impegni alla stessa ora.

- Se l'evento è già nel calendario dell'account, la risposta passa da lì; altrimenti parte un'email all'organizzatore, come fanno gli altri programmi.
- Con *Sì* o *Forse* da un account che non riceve gli inviti nel calendario (IMAP generico, CalDAV) l'evento entra nel calendario predefinito; con *No* ne esce. La card ricorda la risposta.
- Un invito aggiornato aggiorna la copia; per uno annullato la card propone di toglierla.

## 6. Allegati

Obiettivo: capire **a colpo d'occhio** che tipo di file è. Ogni file ha una **tessera icona**: un quadrato arrotondato con lo sfondo tenue nel colore del tipo, l'icona Lucide nel colore pieno e l'estensione in un piccolo badge.

| Tipo | Estensioni (esempi) | Icona Lucide | Colore |
|---|---|---|---|
| PDF | pdf | `FileText` | rosso |
| Documento di testo | doc, docx, odt, pages, rtf | `FileText` | blu |
| Foglio di calcolo | xls, xlsx, ods, numbers, csv | `FileSpreadsheet` | verde |
| Presentazione | ppt, pptx, odp, key | `Presentation` | arancio |
| Immagine | jpg, png, heic, gif, webp, svg | `FileImage` (+ miniatura reale) | viola |
| Video | mp4, mov, mkv | `FileVideo` | fucsia |
| Audio | mp3, m4a, wav | `FileAudio` | rosa |
| Archivio | zip, rar, 7z, tar, gz | `FileArchive` | ambra |
| Codice / dati | js, ts, py, java, c, json, xml, html | `FileCode` | acqua |
| Testo semplice | txt, md, log | `FileType` | ardesia |
| Calendario | ics | `CalendarDays` | accento |
| Contatto | vcf | `Contact` | accento |
| Firmato / cifrato | p7m, p7s, asc, gpg | `FileLock` | grafite |
| Eseguibile | exe, msi, dmg, pkg, app, sh, bat | `FileWarning` | rosso + avviso |
| Altro | — | `File` | grigio |

Il tipo si riconosce dal MIME e dall'estensione; se non coincidono vale il contenuto reale e compare un avviso.

**In lettura**
- Immagini: griglia di miniature (generate in Rust e salvate in cache cifrata); clic → visualizzatore con zoom e scorrimento tra le immagini.
- Altri file: card con tessera icona, nome troncato **al centro** (`Relazione_fin…_v2.pdf`), "PDF · 2,4 MB". Al passaggio: **Anteprima** (PDF, immagini, testo e codice si aprono nell'app), **Salva**, **Apri con…**. In fondo: "Salva tutti (4 · 12 MB)".

**In composizione**
- Stesse card, con anello di avanzamento durante la lettura/codifica e una `X` per rimuovere.
- Trascina e rilascia sul popup, incolla da appunti, pulsante `Paperclip`. Le immagini incollate nel corpo diventano inline.
- Avviso se si supera il limite del provider (es. 25 MB per Gmail) prima dell'invio.

## 7. Avatar dei mittenti

Gli avatar compaiono nella lista, nel messaggio aperto, nei contatti e nell'autocompletamento.

**Fonti**, in ordine (ognuna attivabile in *Impostazioni → Privacy → Avatar*):

1. **Rubrica sincronizzata**: foto dei contatti Google (People API) e iCloud (CardDAV).
2. **Gravatar**: richiesta con l'hash SHA-256 dell'indirizzo e `d=404` (nessuna immagine generica).
3. **Libravatar**: servizio libero e federato (trova anche i server propri dei domini tramite DNS).
4. **Logo del dominio** per aziende e servizi: logo **BIMI** pubblicato nel DNS del dominio, altrimenti l'icona del sito (`apple-touch-icon`/favicon) scaricata dal dominio stesso.
5. **Iniziali** su un colore tenue derivato dall'indirizzo (sempre disponibile, nessuna rete).

Le immagini sono scaricate dal backend Rust (niente cookie, niente referrer), ridimensionate, salvate in cache cifrata e servite al frontend da un protocollo interno. Gli indirizzi senza avatar vengono ricordati per non ripetere richieste inutili. Implicazioni per la privacy in [SECURITY.md §4.1](SECURITY.md#41-avatar).

## 8. Composizione

### 8.1 Popup

- **Popup fluttuante** (isola rialzata, 720 × 640 px, ridimensionabile e spostabile) che non blocca il resto dell'app: si può consultare la posta mentre si scrive.
- **Schermo intero** con il pulsante `Maximize2` o `Mod Shift F`: occupa tutta l'area a destra della barra laterale, con il testo centrato su una larghezza leggibile (max 760 px).
- **Riduci**: il popup diventa una pillola in basso a destra; più bozze aperte si impilano come pillole.
- La croce chiede se **mantenere la bozza o eliminarla**, solo se c'è qualcosa di scritto; il cestino chiede conferma. `Esc` chiude e la bozza resta.
- L'oggetto è in grassetto; il titolo della finestra ha lo stile di quelli delle isole (*Posta in arrivo*).

```
╭──────────────────────────────────────────────────────── ─  ⤢  ✕ ╮
│ Da   [● Gmail · Niccolò ▾]                                       │
│ A    [Mario Rossi ✕] [anna@…✕] ______________        Cc  Ccn     │
│ Oggetto ________________________________________________         │
│──────────────────────────────────────────────────────────────────│
│ ✦ Scrivi con AI │ B  I  U  S │ H ▾ │ • 1. │ ❝ │ 🔗 │ 🎨 │ ⇤ ⇥ │ ⌫ format           │
│                                                                  │
│  Testo ricco…                                                    │
│                                                                  │
│  --                                                              │
│  Firma dell'account                                              │
│──────────────────────────────────────────────────────────────────│
│ [▤ Relazione.pdf ✕] [▦ dati.xlsx ✕]                              │
│ [ Invia | ▾ ]  ⧗ │ 📎  ▤ Modelli  ✍ Firma ▾                🗑    │
╰──────────────────────────────────────────────────────────────────╯
```

### 8.2 Editor rich-text

**Tiptap** (basato su ProseMirror, senza stile proprio) con barra nostra: grassetto, corsivo, sottolineato, barrato, titoli, elenchi puntati/numerati, citazione, link, colore del testo, allineamento, codice, immagine inline, rimuovi formattazione. Scorciatoie Markdown mentre si scrive (`**`, `-`, `>`, `1.`) e **menu `/`** per inserire modelli, firme, tabelle, separatori. Produce HTML pulito più la versione in testo semplice. Opzione "Scrivi in testo semplice" per account o per messaggio.

### 8.3 Destinatari

Chip con avatar, autocompletamento da rubrica + indirizzi usati (ordinati per frequenza di invio), incolla di liste di indirizzi, avviso per indirizzi esterni al dominio quando si risponde a tutti (opzionale).

### 8.4 Invio

`Invia` con menu: *Invia più tardi…* (orari suggeriti + calendario). Dopo l'invio, toast "Inviato · Annulla" per la durata del ritardo configurato.

**Barra in basso**: *Invia*, *Invia più tardi*, clessidra, *Allega*, *Modelli*, *Firma*, cestino. Ogni icona ha il suo colore, al passaggio e nel suo riquadro: arancione la clessidra, accento gli allegati, rosa i modelli, verde la firma, rosso il cestino. Ognuno apre un riquadro con lo stesso aspetto (icona, titolo, una riga di spiegazione, contenuto, azioni in fondo) e **ne resta aperto uno solo**. *Allega* mostra i file con il peso totale; sulla graffetta un numero nel colore d'accento.

Accanto, la clessidra **Avvisami se nessuno risponde**: un interruttore da attivare e poi la scelta del termine (1 giorno, 3 giorni, 1 settimana, 2 settimane). Attiva è arancione. Un divisore la separa da allegati, modelli e firma.

### 8.5 Scrivi con AI

Primo tasto della barra di formattazione, su ogni piattaforma (sul telefono solo «AI»). Apre un riquadro sotto la barra: si scrive la richiesta, si legge la proposta, poi *Usa questo testo*, *Riprova* o *Indietro*. Con del testo già scritto propone anche di correggerlo, accorciarlo o cambiarne il tono, ognuno con la sua icona. La firma e la citazione non si toccano; l'inserimento si annulla.

## 9. Firme e modelli

### 9.1 Firme

- *Impostazioni → Firme*: libreria di firme con editor rich-text (immagini incluse).
- **Firme predefinite per account**: per ogni account si sceglie una firma per i **nuovi messaggi** e una per **risposte e inoltri** (anche "nessuna").
- Posizione nelle risposte: sopra o sotto il testo citato.
- Nel popup, cambiando l'account "Da", la firma si aggiorna da sola (se non l'hai modificata a mano).

### 9.2 Modelli

- *Impostazioni → Modelli*: nome, oggetto, corpo rich-text, allegati opzionali, account predefinito opzionale.
- **Variabili** sostituite all'inserimento: `{{nome}}`, `{{cognome}}`, `{{email}}` (del primo destinatario), `{{mio_nome}}`, `{{data}}`, `{{oggi}}`. Le variabili non risolte restano evidenziate da compilare.
- Inserimento dal pulsante *Modelli* nel popup, dal menu `/` o dalla palette (`Mod K` → "Nuovo da modello…").
- *Salva come modello* dal menu del popup.

## 10. Calendario

Sezione separata (`CalendarDays` nella barra laterale) per **vedere e modificare** i calendari sincronizzati da Google (e iCloud).

- **Barra laterale**: mini-mese, elenco dei calendari raggruppati per account con caselle di visibilità e colori.
- **Isola principale**: viste **Giorno / Settimana / Mese / Agenda** (`ToggleGroup`); nella vista Mese la rotella passa da un mese all'altro, l'Agenda scorre senza pagine nelle due direzioni, linea dell'ora attuale, eventi colorati con il colore del calendario.
- **Interazioni**: trascina su uno spazio vuoto per creare, trascina un evento per spostarlo, trascina il bordo per cambiarne la durata; clic → popover con dettagli e risposta all'invito, che si chiude con un clic fuori (e un doppio clic dato per chiuderlo non crea niente); doppio clic o `Invio` → editor completo in un pannello laterale (titolo, inizio/fine con fuso orario, tutto il giorno, ricorrenza, partecipanti con autocompletamento, luogo, videochiamata (Google Meet creato da Google per i suoi calendari, oppure un indirizzo incollato), descrizione, calendario, promemoria).
- Le modifiche a eventi ricorrenti chiedono "Solo questo · Questo e i successivi · Tutti".
- *Duplica* nei dettagli di un evento apre l'editor con una copia: una volta sola anche se l'evento si ripete, con gli stessi invitati (senza le loro risposte) solo se l'evento è dell'utente.
- Gli inviti senza risposta hanno il bordo e nessuno sfondo; quelli rifiutati sono barrati; il passato è attenuato.
- Il colore di un calendario è quello del server finché non se ne sceglie uno qui.
- Se Google rifiuta l'accesso (API spenta, permesso mancante) un avviso dice che cosa fare e porta alla pagina giusta.

### 10.1 Home

Schermata facoltativa sul modello di Spark (richiesta dell'utente): saluto e data su un cielo che cambia con l'ora, il campo dei comandi, *Chiedi all'AI*, *Il punto della giornata*. Il punto della giornata (ciò che conta tra posta e impegni) compare sotto solo quando lo si chiede, e si chiude. Poi i riquadri: **Da leggere** (i messaggi nuovi delle categorie scelte: di norma solo Persone), **Speciali**, **Ricorda dopo**, **Prossimi impegni** (con quanto manca al prossimo e *Partecipa* se una videochiamata è in corso o entro un quarto d'ora; un evento di più giorni già cominciato non nasconde il prossimo) e in fondo i numeri di Comunicazioni, Notifiche, Newsletter e bozze, colorati solo se c'è qualcosa. **La pagina non scorre mai**: i riquadri si dividono l'altezza e ciò che non ci sta scorre al loro interno. Ognuno porta alla sua parte dell'app (*Vai a…*).

*Impostazioni → Home* (nella Home non c'è un pulsante): mostrarla nella barra, aprire l'app sulla Home o sulla Posta (predefinita), **disposizione**, sezioni visibili e loro ordine, se mostrare anche i **riquadri vuoti** (di norma no), quali **categorie** in *Da leggere*, uno **sfondo per il tema chiaro e uno per quello scuro**, disegnati con sfumature in CSS, e il **tono delle finestre** (*Neutro*, *Leggero*, *Deciso*): quanto isole, menu e finestre prendono il colore dello sfondo.

## 11. Contatti

Lista virtualizzata con indice alfabetico e avatar, ricerca istantanea (nome, indirizzo, telefono), dettaglio nell'isola di destra con modifica in linea, scorciatoie "Scrivi" e "Vedi messaggi". La stessa persona in più rubriche compare **una volta sola**, con un puntino per account; ogni scheda si modifica per conto suo. Nella barra laterale si sceglie una sola rubrica.

## 12. Impostazioni

L'app è **altamente personalizzabile**: ogni comportamento descritto in questo documento ha un'impostazione. Le schede e il loro ordine sono **gli stessi su ogni piattaforma**: Flymail, Account, Posta e calendario, Intelligenza artificiale, Sistema. Dove una scheda non serve (le scorciatoie e gli agenti sul telefono) una pagina lo dice. Finestra con navigazione a sinistra e ricerca in cima (`Mod F`), che trova ogni voce anche con altre parole («undo», «mailto») e la evidenzia; le stesse voci si trovano con `Mod K`. Le modifiche si applicano subito; *Avanzate* permette di esportare e importare le impostazioni.

| Sezione | Impostazioni |
|---|---|
| **Generale** | schermata d'avvio, Home nella barra, conferma prima di spostare 20 o più conversazioni insieme |
| **AI** | aiuto dell'AI, permesso di inviare i testi a Claude (computer), prova del collegamento, **modello** (Automatico, Haiku, Sonnet, Opus, Fable), **impegno** e modello per leggere le mail sul computer, **variante di Gemini Nano** sul telefono, *Come conta nel tuo account*, **autonomia dei comandi**, **dalle mail al calendario** (leggi le mail e trova gli eventi; aggiungili da sola al calendario), con un rimando anche in Calendario; **leggi tutta la posta una volta** (Con calma, Più in fretta, In pausa), con la barra e il numero di mail guardate; **rispondi al telefono** sul computer; **usa il Claude del computer** sul telefono, con tre passi (collega i dispositivi, accendi l'opzione sul computer, prova) che si spuntano da soli |
| **Specifiche del dispositivo** | ciò che vale solo qui. Computer: avvio con il sistema, app predefinita per la posta, pannello di lettura, barra laterale, composizione a schermo intero, gesti con il mouse, cartella dei dati. Telefono: avvisi, suoni, batteria, controlli |
| **Aspetto** | tema (Sistema/Chiaro/Scuro), colore d'accento, densità (comoda/compatta), dimensione del testo (90–125%), righe di anteprima (0–2), mostra avatar, mostra chip allegati, indicatore account (striscia/puntino/anello/nessuno), **colore dell'AI** (Aurora, Nebulosa, Notte) per ogni tema, riduci animazioni |
| **Account** | per ogni account: **che cosa usare** (posta, calendari, contatti), **nome**, **icona**, **colore**, connessione e modalità legacy, diagnostica; ordine degli account. Firme e notifiche per account sono nelle loro sezioni |
| **Home** | disposizione, riquadri e loro ordine, categorie in *Da leggere*, riquadri vuoti, lunghezza, sfondo chiaro e scuro |
| **Posta in arrivo** | Smart Inbox (a sezioni / a schede / classica), messaggi per sezione, gruppo "Lette", **regole mittente/dominio → categoria**, **ciò che ha imparato dalle correzioni**, ordine dei messaggi nella conversazione, quando segnare come letto (subito / dopo N secondi / mai), cosa aprire dopo archivia/cestina (successivo / precedente / torna alla lista) |
| **Gesti** | le 4 azioni di swipe con anteprima animata, sensibilità |
| **Composizione** | ritardo "annulla invio" (0–60 s), risposta predefinita (rispondi / rispondi a tutti: scambia i pulsanti e i tasti `r` e `a`), avvisi destinatari esterni, promemoria "hai citato un allegato ma non c'è" |
| **Firme** | libreria e assegnazione per account |
| **Modelli** | libreria dei modelli |
| **Calendario** | vista predefinita, primo giorno della settimana, ore lavorative, durata e promemoria predefiniti, numeri delle settimane, calendario predefinito per i nuovi eventi |
| **Notifiche** | per account e per categoria (es. solo Persone), suono, anteprima del contenuto nella notifica, promemoria eventi, ore di silenzio |
| **Privacy** | immagini remote (blocca / chiedi / consenti), anti-tracciamento, pulizia dei parametri di tracciamento nei link, **fonti degli avatar** (rubrica, Gravatar, Libravatar, loghi dei domini) |
| **Scorciatoie** | elenco riassegnabile, ripristina predefinite |
| **Agenti (MCP)** | profili, permessi, attività; connessione: server HTTP, porta, tempo per approvare, resta attiva quando chiudi la finestra (vedi §13) |
| **Aggiornamenti** | versione installata; **Cerca aggiornamenti** (stati: aggiornato · disponibile vX.Y.Z con note di rilascio e data · download con barra di avanzamento · pronto, "Riavvia e aggiorna" · errore spiegato); controllo automatico all'avvio e ogni 24 h (sì/no, default sì: avvisa, non installa mai da solo); **token GitHub** (incolla, sostituisci, rimuovi; mostra solo "salvato il …", mai il token; link alle istruzioni per crearlo); **Novità delle versioni**: le ultime tre e, a richiesta, le precedenti, divise in Novità, Migliorie, Cambiamenti e Correzioni, con un'etichetta per ciò che riguarda solo una piattaforma. Al primo avvio dopo un aggiornamento un avviso le propone |
| **Avanzate** | livello di log, svuota cache, ricostruisci indice di ricerca, esporta/importa impostazioni |

**Previste all'inizio e non fatte** (nessuna funzione dipende da loro): lingua inglese; nome del mittente, cartelle da sincronizzare e cartella archivio per account; ordine e scelta delle categorie, *Speciali in alto*, Smart Inbox solo per alcuni account, posta senza conversazioni; formato testo semplice, carattere predefinito e posizione della citazione; secondo fuso orario; `mailto:` su Windows. I giorni di sincronizzazione iniziale non servono più: si scarica tutto, a partire dai messaggi recenti.

## 13. Altre schermate

| Schermata | Contenuto | Componenti shadcn |
|---|---|---|
| **Benvenuto** | tema, "Aggiungi il primo account" | Button, Card |
| **Aggiungi account** | 1. provider (Google, iCloud, IMAP: senza nomi di singoli gestori) · 2. indirizzo: i server si trovano da soli e si vedono prima di chiedere la password (modificabili); se la casella è di Google si passa a Google · 3. password e **prova reale** di ricezione e invio, con errori spiegati; se il problema è TLS si dice quale ("offre solo DHE con chiave a 1024 bit") e si propone la modalità legacy per quell'account · 4. **nome e colore** | Dialog, Input, Select |
| **Ricerca** | §16.2 | Dialog, Badge |
| **Account → Connessione** | server, sicurezza, nome utente, password (vuota = invariata), interruttore **Modalità compatibilità legacy** con avviso di due righe e opzioni; "Prova e salva" non salva nulla che non funzioni | Dialog, Tabs, Switch, Select, Input |
| **Account → Diagnostica** | ultimo report TLS (protocollo, cifrario, scambio chiavi, certificati e impronte), **Esegui sonda** con l'elenco dei tentativi e il motivo | Tabs |
| **Agenti → Profili** | una riga per profilo con livello, ultimo uso e interruttore; **Collega Claude** guida in tre passi (programma, libertà, collegamento) con un elenco che si spunta da solo mentre Flymail scrive la configurazione, prova la connessione e aspetta che Claude arrivi. Per gli altri programmi mostra il token una volta e i testi da copiare | Tabs, Switch |
| **Profilo** | livello (Nessuno · Sola lettura · Lettura e bozze · Con conferma · Completo, con l'avviso); eccezioni in una matrice account × (Posta, Calendario, Contatti); "Può eliminare definitivamente"; nuovo token, elimina | Select, Switch, AlertDialog |
| **Agenti → Attività** | registro con filtri (profilo, esito, solo le modifiche), dettaglio, "Annulla" dove possibile | Select, Switch |
| **Richiesta di approvazione** | chi chiede, che cosa, destinatari, testo o elenco, scadenza, **Approva / Rifiuta** (inattivi per i primi istanti); `Esc` la mette da parte nell'indicatore | AlertDialog |
| **Interruttore d'emergenza** | nel menu della tray, nell'indicatore, nelle impostazioni e in `Mod K`: un clic, nessuna conferma, toast con "Riattiva…" | DropdownMenu, Sonner |

**Indicatore agente**: pillola in fondo alla barra laterale (in modalità icone: solo il puntino) con nome del profilo e azione corrente; clic → ultime azioni, link all'attività, interruttore d'emergenza. Se un agente aspetta una risposta diventa gialla e il clic riapre la richiesta.

**Stati vuoti**: un'icona Lucide sottile e una frase ("Posta in arrivo vuota. Goditi il silenzio.").

**Errori di account**: banner in cima alla lista con l'azione da fare ("Google ha revocato l'accesso — Ricollega", "Il server ha rifiutato TLS — Apri diagnostica").

## 14. Componenti

**shadcn/ui** (generati con la CLI e personalizzati: sono codice nostro): `accordion`, `alert`, `alert-dialog`, `avatar`, `badge`, `button`, `calendar`, `card`, `checkbox`, `collapsible`, `command`, `context-menu`, `dialog`, `dropdown-menu`, `form`, `hover-card`, `input`, `kbd`, `label`, `popover`, `progress`, `radio-group`, `resizable`, `scroll-area`, `select`, `separator`, `sheet`, `sidebar` (con modalità icone), `skeleton`, `slider`, `sonner`, `switch`, `table`, `tabs`, `textarea`, `toggle`, `toggle-group`, `tooltip`.

**Componenti di prodotto**: `IslandLayout`, `AppSidebar`, `ThreadList` (virtualizzata), `ThreadRow`, `SwipeableRow`, `SmartInboxSection`, `SenderAvatar`, `AccountBadge`, `AttachmentTile`, `AttachmentCard`, `AttachmentChip`, `ImageViewer`, `MessageView` (iframe sicuro con autoaltezza), `ComposePopup`, `RichEditor` (Tiptap), `RecipientInput`, `SignaturePicker`, `TemplatePicker`, `ColorPicker` (tavolozza + libero), `SwipeActionEditor`, `CalendarDayWeekGrid`, `CalendarMonthGrid`, `EventEditor`, `TlsReportView`, `PermissionMatrix`, `AgentIndicator`, `ApprovalDialog`.

## 15. Icone (Lucide)

Stroke 1.75, 16 px nell'interfaccia, 18 px nelle barre azioni.

| Concetto | Icona |
|---|---|
| Sezioni Home, Posta, Calendario, Contatti, Impostazioni | `House`, `Mail`, `CalendarDays`, `BookUser`, `Settings` |
| Gruppi delle card: da fare, spese, consegne, biglietti, prenotazioni, impegni | `ListTodo`, `Coins`, `Package`, `Ticket`, `BedDouble`, `CalendarCheck2` |
| In arrivo, Inviati, Bozze, Cestino, Spam, Archivio | `Inbox`, `Send`, `FilePen`, `Trash2`, `ShieldAlert`, `Archive` |
| Speciali, Etichetta, Cartella | `Star`, `Tag`, `Folder` |
| Categorie | `User`, `Megaphone`, `Bell`, `Newspaper`, `MailOpen` |
| Scrivi, Rispondi, Rispondi a tutti, Inoltra | `SquarePen`, `Reply`, `ReplyAll`, `Forward` |
| Allegati | vedi §6; aggiungi allegato `Paperclip` |
| Modelli, Firma | `LayoutTemplate`, `Signature` |
| Schermo intero, Riduci | `Maximize2` / `Minimize2`, `Minus` |
| Comprimi barra laterale | `PanelLeftClose` / `PanelLeftOpen` |
| Legacy, Diagnostica, Certificato | `TriangleAlert`, `Stethoscope`, `Fingerprint` |
| Agente, Interruttore d'emergenza, Token | `Bot`, `OctagonX`, `KeyRound` |
| Sync, Offline, Errore | `RefreshCw`, `CloudOff`, `CircleAlert` |
| Immagini bloccate | `ImageOff` |

## 16. Scorciatoie da tastiera

`Mod` = `⌘` su macOS, `Ctrl` su Windows. Le scorciatoie a lettera singola valgono fuori dai campi di testo. Tutte riassegnabili; `?` mostra l'elenco.

| Ambito | Tasto | Azione |
|---|---|---|
| Globale | `Mod K` | comandi (§16.1) |
| | `g h` o `Mod Shift 0` | Home |
| | `/` o `Mod F` | cerca nella posta (§16.2) |
| | `c` | scrivi |
| | `Mod Shift 1` / `2` / `3` | sezione Posta / Calendario / Contatti |
| | `g` poi `i` / `s` / `d` / `t` / `a` | In arrivo / Speciali / Bozze / Inviati / Archivio |
| | `Mod 1…9` | account N (`Mod 0` = posta unificata) |
| | `Mod ,` | impostazioni |
| | `Mod \` | comprimi/espandi barra laterale |
| | `?` | elenco scorciatoie |
| Lista | `j` / `k` (o `↓` / `↑`) | successivo / precedente |
| | `Invio` o `o` | apri |
| | `x` | seleziona; `Mod A` tutti |
| | `e` | archivia |
| | `#` o `Canc` / `Backspace` | cestina |
| | `b` | ricorda dopo… |
| | `v` / `l` | sposta in… / etichetta… |
| | `s` | speciale |
| | `Shift U` / `Shift I` | segna non letto / letto |
| | `Tab` / `Shift Tab` | sezione successiva / precedente della Smart Inbox |
| | `z` o `Mod Z` | annulla l'ultima azione |
| | `Esc` | deseleziona / torna alla lista |
| Lettura | `r` / `a` / `f` | rispondi / rispondi a tutti / inoltra |
| | `n` / `p` | messaggio successivo / precedente nel thread |
| Composizione | `Mod Invio` | invia |
| | `Mod Shift F` | schermo intero |
| | `Mod Shift M` | riduci a pillola |
| | `Mod Shift T` | inserisci modello |
| | `Mod Shift D` | elimina bozza |
| | `Esc` | chiudi (la bozza resta) |
| Calendario | `t` | oggi |
| | `d` / `w` / `m` / `a` (o `1`…`4`) | giorno / settimana / mese / agenda |
| | `←` / `→` | periodo precedente / successivo |
| | `n` | nuovo evento |

### 16.1 Comandi (`Mod K`)

Una finestra al centro, come in Spark: si scrive che cosa si vuole fare e `Invio` lo fa.

- **Prima ciò che riguarda quello che si ha davanti**: con una conversazione aperta o selezionata le sue azioni, nel calendario le viste e il nuovo evento, nei contatti le azioni sulla persona. In cima è scritto a che cosa si applicano.
- Poi creare (messaggio, evento, contatto, da modello), andare (sezioni, cartelle, account), impostazioni e tema.
- In cima **Chiedi all'AI** (`Mod J`), l'unica riga colorata: tutte le altre icone sono grigie. Apre un pannello uguale con la sfumatura dell'AI, per domande e comandi su posta, calendario e contatti. In basso il **livello di autonomia** ([SECURITY.md §5.8](SECURITY.md#58-comandi-allai)), con la sua icona, e la conversazione a cui si riferisce, che si può togliere. Le proposte iniziali partono da ciò che c'è davvero (chi aspetta una risposta, il prossimo impegno, la mail aperta) e dalle richieste fatte più spesso, ricordate solo su quel dispositivo; spariscono appena si scrive. Il testo si allarga con la richiesta. Mentre lavora i passaggi compaiono uno sotto l'altro, uniti da una linea, con icona, parole semplici e una spunta quando finiscono; poi si raccolgono in una pillola che si riapre. La risposta elenca i passi: ognuno si apre per vederne i dettagli, si toglie, e dopo si apre o si annulla. Le azioni avviate si completano una alla volta, fino a «Fatto tutto». Ciò che arriva ad altri è già aperto.
- Ogni riga mostra a destra la sua **scorciatoia**, quella attuale se è stata cambiata.
- La ricerca ignora accenti e maiuscole e trova anche sinonimi ("elimina" per *Cestina*), persone, eventi e, per ultima, la ricerca nella posta.

### 16.2 Cerca nella posta (`Mod F`)

La stessa finestra di `Mod K` e `Mod J`, con gli stessi gesti; sul telefono a tutto schermo. I risultati compaiono mentre si scrive.

- **Filtri** sotto il campo. Prima i **gruppi** delle card (§5) che ci sono davvero nella posta, con quante conversazioni; premuto un gruppo compaiono le sue tipologie, per restringere. *Tutte le categorie* mostra l'elenco intero, diviso per gruppi. Poi i filtri rapidi: da leggere, speciali, allegati, periodo.
- **Cerca con l'AI** (`Mod Invio`) traduce le parole dell'utente in una ricerca, e solo quando la si chiede: una riga dice che cosa ha capito e quale ricerca ha scritto, e *Togli* torna a prima. Il modello non vede i messaggi.
- `Invio` apre la conversazione scelta; `Maiusc Invio` o *Mostra tutti nella lista* porta i risultati nella lista; `Backspace` a campo vuoto toglie l'ultimo filtro, poi torna ai comandi.
- Le ultime ricerche restano solo sul dispositivo.

## 17. Accessibilità

- Tutto si usa con la tastiera; anello di focus visibile (accento, 2 px).
- Lista come `listbox` con `aria-activedescendant` (compatibile con la virtualizzazione); calendario come `grid`.
- **Ogni azione di swipe ha un equivalente** da tastiera, menu contestuale e pulsante al passaggio del mouse.
- Pulsanti-icona con `aria-label` e tooltip; tessere degli allegati con il tipo scritto per esteso per gli screen reader ("PDF, 2,4 megabyte").
- Contrasto AA verificato dai token; nessuna informazione affidata solo al colore (account = colore + nome nel tooltip; tipo di file = colore + icona + estensione).
- Dimensione del testo regolabile, rispetto di `prefers-reduced-motion` e `prefers-color-scheme`.
- Verifica con VoiceOver in fase 7 e `axe-core` nei test del frontend.

## 18. Notifiche native

- Nuova posta: una notifica per messaggio fino a tre, oltre un riepilogo per account ("5 nuovi messaggi"); filtrabili per **categoria** (default: solo *Persone*) e per account, con o senza anteprima; silenziate con l'app in primo piano e nelle **ore di silenzio**. Un clic apre la conversazione.
- Promemoria degli eventi: anche nelle ore di silenzio, ma senza suono. Con l'app in primo piano compaiono dentro la finestra, perché macOS non mostrerebbe niente.
- Conversazioni che tornano da *Ricorda dopo* o a cui nessuno ha risposto.
- Richieste di approvazione MCP (sempre, anche con le altre notifiche spente).
- Errori di autenticazione che richiedono un'azione.

## 19. Telefono

Stessi token, componenti e testi del computer; cambia la disposizione. Le regole stanno nella variante `phone:` e nel guscio `features/phone`.

- **Una schermata alla volta**. In basso le sezioni (Posta con il numero dei non letti, Calendario, Contatti e, a destra, Home); in alto il titolo e le azioni; un pulsante flottante per ciò che si crea lì (messaggio, evento, contatto) e, sopra, uno più piccolo per l'AI. Cartelle, account, calendari e rubriche nel **menu laterale**, con lo stato e le Impostazioni in fondo.
- **Indietro** (gesto o tasto) chiude ciò che è aperto sopra: finestra, compositore, lettore, selezione, ricerca; poi torna alla sezione iniziale e infine esce.
- **Bordi**: si disegna sotto le barre di sistema e si rispettano i margini comunicati da Android, anche per menu ed elenchi a comparsa (`src/lib/insets.ts`). La pagina finisce dove comincia la tastiera.
- **Misure**: elementi toccabili di almeno 40 px, testo e spazi un po' più grandi, su cui agisce ancora *Dimensione del testo*.
- **Larghezza**: la pagina non è mai più larga dello schermo. Le barre di formattazione scorrono di lato nella loro riga (classe `strip` in `globals.css`); le altre scelte vanno a capo. I titoli stanno sopra e i contatori sotto.
- **Calendario**: *Mese* è una griglia con i pallini degli eventi e, sotto, l'elenco del giorno scelto. *Settimana* ha in alto i sette giorni e sotto tre colonne che scorrono di lato; *Giorno* lo stesso con una colonna. Un tocco su un'ora libera mostra «+ ora», un secondo tocco apre l'editor. *Agenda* è come sul computer.
- **Gesti**: scorrimento delle righe come in §4.3, pressione lunga per selezionare (poi basta un tocco), tiro verso il basso per aggiornare, scorrimento laterale nel calendario per cambiare periodo.
- **Lettore**: in alto le stesse azioni del computer; in basso *Rispondi* su due terzi della larghezza e *Rispondi a tutti* e *Inoltra* come sole icone. Le mail più larghe dello schermo si rimpiccioliscono per starci. Gli allegati si aprono con un tocco, si condividono o si salvano in Download. Il testo si seleziona con il menu di Android; tenendo premuto un **link** si vede l'indirizzo intero, con l'avviso se il testo ne dice un altro, e *Apri*, *Copia*, *Condividi*.
- **Impostazioni** a due livelli: elenco delle sezioni, poi la sezione. Le sezioni sono quelle del computer; Scorciatoie e Agenti spiegano perché qui non si applicano.
- **Notifiche** della posta con l'avatar di chi scrive e il colore dell'account, in uno di due modi a scelta (*Specifiche del dispositivo → Colore dell'account negli avvisi*): **linea** accanto al nome (predefinita) o **anello** attorno all'avatar. Il segno di Flymail resta blu. Un gruppo per ogni account, con il suo nome se sono più di uno.
- **Finestre a tutto schermo** (menu laterale, impostazioni, ricerca): non sono modali per Radix, che bloccando la pagina ridisegnava la lista e la faceva lampeggiare; il velo è nostro (`components/ui/veil.tsx`).
- **Notifiche** con *Già letto · Elimina · Archivia*, divise in canali (posta, eventi, promemoria) da regolare in Android.
