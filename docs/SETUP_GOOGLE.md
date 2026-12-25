# Collegare un account Google a Flymail

Flymail usa le API di Google (Gmail, Calendar, People) con **le tue credenziali OAuth**, create in un tuo progetto Google Cloud. È gratuito e si fa una volta sola. Nessun dato passa da server di terzi: l'app parla direttamente con Google.

> Le voci della console cambiano nome di tanto in tanto e possono comparire in inglese. I passaggi sono stati riletti sulla documentazione ufficiale il 2026-12-24 ([guida di Google](https://support.google.com/cloud/answer/15544987)); la prova sulla console reale è ancora da fare.

## Quale strada scegliere

| | **A. Modalità personale** (consigliata) | **B. App esterna** |
|---|---|---|
| Account Google collegabili | solo quello con cui crei il progetto | più di uno |
| Avviso "Google non ha verificato questa app" | no | sì, da superare al primo accesso |
| Scadenza dopo 7 giorni | no | no, ma solo se la pubblichi "In produzione" |

La scelta è **definitiva per quel progetto**: per cambiare strada si crea un altro progetto. Flymail salva **un solo client** alla volta, quindi per collegare due account Google diversi serve la strada B.

## Strada A — Modalità personale

### 1. Crea il client

1. Apri <https://console.cloud.google.com/auth/overview/personal> con **l'account Google che vuoi collegare a Flymail**.
2. **Progetto**: lascia che ne crei uno nuovo.
3. **Tipo di applicazione** (*Application type*): **App desktop** (*Desktop app*).
4. Non selezionare la casella per gli agenti AI.
5. Accetta i termini di servizio → **Continua**.
6. Copia **ID client** e **Client secret**, oppure scarica il JSON, **prima di chiudere la finestra**: Google mostra il secret una volta sola.

### 2. Abilita le API

Con lo stesso progetto selezionato in alto, apri ogni pagina e premi **Abilita**:

- [Gmail API](https://console.cloud.google.com/apis/library/gmail.googleapis.com)
- [Google Calendar API](https://console.cloud.google.com/apis/library/calendar-json.googleapis.com)
- [People API](https://console.cloud.google.com/apis/library/people.googleapis.com)

Poi vai a [Collega l'account in Flymail](#collega-laccount-in-flymail).

## Strada B — App esterna

Un progetto esterno in stato **Test** emette refresh token che **scadono dopo 7 giorni**: va pubblicato. Per un'app non verificata resta un limite di 100 utenti in tutto.

1. [Console](https://console.cloud.google.com/) → selettore dei progetti → **Nuovo progetto**, nome `Flymail`. Poi abilita le tre API qui sopra.
2. **Google Auth Platform** → **Inizia**: nome `Flymail`, email di assistenza = la tua, pubblico **Esterno**, email di contatto = la tua.
3. **Accesso ai dati** (*Data access*) → **Aggiungi o rimuovi ambiti** → incolla nel campo per l'aggiunta manuale → **Aggiorna** e **Salva**:

   | Ambito | Serve per |
   |---|---|
   | `https://mail.google.com/` | posta completa, inclusa l'eliminazione definitiva (ambito "limitato") |
   | `https://www.googleapis.com/auth/calendar` | leggere e modificare i calendari |
   | `https://www.googleapis.com/auth/contacts` | leggere e modificare i contatti |
   | `https://www.googleapis.com/auth/contacts.other.readonly` | "altri contatti" per l'autocompletamento |
   | `openid`, `https://www.googleapis.com/auth/userinfo.email`, `https://www.googleapis.com/auth/userinfo.profile` | sapere quale account hai collegato |

4. **Pubblico** (*Audience*) → **Pubblica app**: lo stato deve diventare **In produzione**.
5. **Client** → **Crea client** → **App desktop** → **Crea**. Copia subito ID client e secret.

> Per le app desktop il "client secret" non è considerato davvero segreto, perché finisce sul computer dell'utente. Flymail lo salva comunque nel portachiavi del sistema. La sicurezza del flusso viene da PKCE e dal redirect su `127.0.0.1`.

**Secret perso?** Pagina del client → **Aggiungi secret** (*Add Secret*), poi in Flymail *Impostazioni → Account → Client OAuth di Google → Sostituisci*.

## Collega l'account in Flymail

1. Flymail → **Aggiungi account → Google**.
2. Incolla ID client e client secret (si inseriscono una volta; valgono per tutti i tuoi account Google).
3. Si apre il browser: scegli l'account.
4. Solo con la strada B: schermata **"Google non ha verificato questa app"** → **Avanzate** → **Vai a Flymail (non sicura)**. È la tua app, nel tuo progetto: l'avviso è previsto.
5. Google mostra le autorizzazioni, a volte con una **casella per ciascuna**: **selezionale tutte**, altrimenti alcune funzioni non andranno (Flymail ti dirà quali mancano).
6. Il browser mostra "Puoi chiudere questa scheda" e Flymail inizia la sincronizzazione.

## Calendario e contatti non compaiono

Servono la **Google Calendar API** e la **People API** nello stesso progetto del client (punto 2 della strada A): dopo averle abilitate possono passare alcuni minuti. Flymail riprova da solo ogni 15 minuti e quando torni sulla sua finestra, e nella sezione *Calendario* o *Contatti* dice quale manca.

Se invece dice che **manca il permesso**, durante il collegamento non era selezionata la casella dei calendari o dei contatti: *Impostazioni → Account → Ricollega* e selezionale tutte.

## Errore `invalid_grant`

Significa che Google non accetta più il refresh token. Flymail mette l'account in stato **"Da ricollegare"** e mostra un banner con il pulsante **Ricollega**, che ripete il collegamento senza perdere la cache locale. Cause possibili:

| Causa | Cosa fare |
|---|---|
| Strada B: il progetto è in stato **Test** (scadenza dopo 7 giorni) | Strada B, passo 4: pubblica l'app **In produzione**, poi Ricollega. |
| Hai revocato l'accesso da <https://myaccount.google.com/permissions> | Ricollega (se vuoi). |
| Hai cambiato la password Google (per gli ambiti Gmail i token vengono revocati) | Ricollega. |
| Token inutilizzato per 6 mesi | Ricollega. |
| Più di 100 token emessi per lo stesso client e account (l'ultimo invalida il più vecchio) | Succede solo collegando lo stesso account moltissime volte; Ricollega. |
| Orologio del computer molto sbagliato | Correggi data e ora, poi Riprova. |

Flymail distingue `invalid_grant` dagli errori di rete: senza connessione l'account resta "Offline" e riprova da solo, senza chiederti nulla.

## Errore `client_user_mismatch`

Con la modalità personale può accedere solo l'account che ha creato il progetto. Ripeti l'accesso con quell'account, oppure usa la strada B.

## Piano di riserva

Se un giorno Google bloccasse gli ambiti limitati per le app non verificate, la posta Gmail resta collegabile come **account IMAP** con una *password per le app* (richiede la verifica in due passaggi), perdendo etichette native e thread di Gmail. Calendario e contatti Google richiedono invece OAuth.
