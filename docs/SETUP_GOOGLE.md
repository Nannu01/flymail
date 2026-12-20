# Collegare un account Google a Flymail

Flymail usa le API di Google (Gmail, Calendar, People) con **le tue credenziali OAuth**, create in un tuo progetto Google Cloud. È gratuito e si fa una volta sola (circa 10 minuti). Nessun dato passa da server di terzi: l'app parla direttamente con Google.

> Le voci del menu della Google Cloud Console cambiano nome di tanto in tanto. Se non trovi una voce, cerca il nome nella barra di ricerca in alto nella console. Ultima verifica di questa guida: **da fare in fase 2**, con la console reale.

## Perché "In produzione" e non "Test"

Un progetto OAuth in stato **Test** emette refresh token che **scadono dopo 7 giorni**: dovresti ricollegare l'account ogni settimana. In stato **In produzione** il token non scade col tempo. Per un'app non verificata da Google valgono due limiti, irrilevanti per uso personale:

- al massimo **100 utenti** (sei tu);
- al primo accesso Google mostra l'avviso **"Google non ha verificato questa app"**, da superare una volta con *Avanzate → Vai a Flymail (non sicura)*.

Non serve inviare l'app alla verifica di Google.

## Passi

### 1. Crea il progetto

1. Vai su <https://console.cloud.google.com/> ed entra con il tuo account Google.
2. In alto, selettore dei progetti → **Nuovo progetto**. Nome: `Flymail` (o quello che vuoi). Organizzazione: nessuna. **Crea**, poi selezionalo.

### 2. Abilita le API

Menu → **API e servizi → Libreria**. Cerca e abilita (**Abilita**) una alla volta:

- **Gmail API**
- **Google Calendar API**
- **People API**

### 3. Configura la schermata di consenso (Google Auth Platform)

Menu → **API e servizi → Schermata consenso OAuth** (oppure **Google Auth Platform**). Se è la prima volta, **Inizia**:

1. **Informazioni sull'app**: nome `Flymail`, email di assistenza = la tua.
2. **Pubblico**: **Esterno**.
3. **Dati di contatto**: la tua email. Accetta le norme → **Crea**.

Poi:

4. **Accesso ai dati** (*Data access*) → **Aggiungi o rimuovi ambiti** e aggiungi (puoi incollarli nel campo "Aggiungi manualmente"):

   | Ambito | Serve per |
   |---|---|
   | `https://mail.google.com/` | posta completa, inclusa l'eliminazione definitiva (ambito "limitato") |
   | `https://www.googleapis.com/auth/calendar` | leggere e modificare i calendari |
   | `https://www.googleapis.com/auth/contacts` | leggere e modificare i contatti |
   | `https://www.googleapis.com/auth/contacts.other.readonly` | "altri contatti" per l'autocompletamento |
   | `openid`, `https://www.googleapis.com/auth/userinfo.email` | sapere quale account hai collegato |

   **Salva**. La console avviserà che alcuni ambiti sono "sensibili" o "limitati" e richiedono verifica: per uso personale entro 100 utenti non serve.

5. **Pubblico** (*Audience*) → **Stato di pubblicazione** → **Pubblica app** → conferma. Lo stato deve diventare **In produzione**. *Non* serve aggiungere utenti di test.

### 4. Crea le credenziali OAuth

1. **Client** (*Clients*, o **Credenziali → Crea credenziali → ID client OAuth**).
2. Tipo di applicazione: **App desktop**. Nome: `Flymail desktop`. **Crea**.
3. Copia **ID client** e **Client secret** (o scarica il JSON).

> Per le app desktop Google considera il "client secret" non confidenziale (finisce comunque sul computer dell'utente). Flymail lo salva comunque nel portachiavi del sistema. La sicurezza del flusso viene da PKCE e dal redirect su `127.0.0.1`.

### 5. Collega l'account in Flymail

1. Flymail → **Aggiungi account → Google**.
2. Incolla ID client e client secret (si inseriscono una volta; valgono per tutti i tuoi account Google).
3. Si apre il browser: scegli l'account.
4. Schermata **"Google non ha verificato questa app"** → **Avanzate** → **Vai a Flymail (non sicura)**. È la tua app, nel tuo progetto: l'avviso è previsto.
5. Google mostra le autorizzazioni, a volte con una **casella per ciascuna**: **selezionale tutte**, altrimenti alcune funzioni non andranno (Flymail ti dirà quali mancano).
6. Il browser mostra "Puoi chiudere questa scheda" e Flymail inizia la sincronizzazione.

## Errore `invalid_grant`

Significa che Google non accetta più il refresh token. Flymail mette l'account in stato **"Da ricollegare"** e mostra un banner con il pulsante **Ricollega**, che ripete il passo 5 senza perdere la cache locale. Cause possibili:

| Causa | Cosa fare |
|---|---|
| Il progetto è in stato **Test** (scadenza dopo 7 giorni) | Passo 3.5: pubblica l'app **In produzione**, poi Ricollega. |
| Hai revocato l'accesso da <https://myaccount.google.com/permissions> | Ricollega (se vuoi). |
| Hai cambiato la password Google (per gli ambiti Gmail i token vengono revocati) | Ricollega. |
| Token inutilizzato per 6 mesi | Ricollega. |
| Più di 100 token emessi per lo stesso client e account (l'ultimo invalida il più vecchio) | Succede solo collegando lo stesso account moltissime volte; Ricollega. |
| Orologio del computer molto sbagliato | Correggi data e ora, poi Riprova. |

Flymail distingue `invalid_grant` dagli errori di rete: senza connessione l'account resta "Offline" e riprova da solo, senza chiederti nulla.

## Piano B

Se un giorno Google bloccasse gli ambiti limitati per le app non verificate, la posta Gmail resta collegabile come **account IMAP** con una *password per le app* (richiede la verifica in due passaggi), perdendo etichette native e thread di Gmail. Calendario e contatti Google richiedono invece OAuth.
