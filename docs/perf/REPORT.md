# Prestazioni dell'app — fase 7

**Data**: 2026-12-25 · **Macchina**: Apple M1, 16 GB, macOS 26.0 · **Versione**: 0.7.0, build `release`

**Dati**: 100.000 messaggi sintetici in un database cifrato di circa 300 MB. L'app è quella vera: Rust, SQLCipher e WebView, con la finestra in vista. Le misure sono prese dalla pagina, premendo gli stessi pulsanti che preme l'utente, e finiscono quando il nuovo contenuto è sullo schermo.

## Risultati

| Misura | Limite | p50 | p95 | Esito |
|---|---|---|---|---|
| Avvio → interfaccia visibile (4 avvii) | 400 ms | 583 ms | 595 ms | ✗ |
| Avvio → lista utilizzabile (4 avvii) | 800 ms | 694 ms | 714 ms | ✓ |
| Apertura di una cartella (24 volte) | 100 ms p95 | 56 ms | 66 ms | ✓ |
| Ricerca, dalla pagina e ritorno (60 ricerche) | 50 ms p95 | 40 ms | 49 ms | ✓ al limite |
| Apertura di un messaggio in cache (12 volte) | 50 ms | 47 ms | 59 ms | ✓ di solito |
| Dal tasto al fotogramma successivo (10 volte) | 16 ms | 2 ms | 4 ms | ✓ |
| Scorrimento continuo, 8 s | 60 fps, mai oltre 32 ms | 60 fps | 19 ms | ✓ (massimo 26 ms) |
| Memoria appena avviata, a riposo | 250 MB | 170 MB | — | ✓ |
| Memoria dopo le prove qui sopra | 250 MB | 303 MB | — | ✗ |
| Processore a riposo, in 20 s | — | 0,01 s | — | circa 0,05% |

Memoria: somma dell'impronta (`footprint`) dell'app e dei tre processi di WebKit che apre.

## Che cosa si è trovato

**Apertura di un messaggio: da 381 a 47 ms.** Il database risponde in 1 ms, ma tra un messaggio e l'altro passava per un istante la schermata vuota, e il nuovo messaggio aspettava che svanisse. Ora quello che esce lascia subito il posto. In più i colori del tema si calcolano una volta sola, non a ogni messaggio.

## Limiti mancati

- **Finestra in 580 ms invece di 400.** Il conto parte dal lancio del processo: circa 230 ms passano prima che parta il nostro codice (macOS carica l'app e crea la finestra con il suo WebView), 150 vanno a Portachiavi, database e pagina, 190 a caricare e disegnare l'interfaccia. Piano, se darà fastidio: caricare Calendario, editor e Impostazioni solo quando si aprono, così la pagina iniziale pesa meno.
- **Memoria oltre 250 MB dopo un uso intenso.** Metà è del processo Rust, soprattutto per la cache di SQLite (al massimo 64 MB per connessione), che aiuta la ricerca a restare sotto i 50 ms. Piano, se servirà: cache più piccola per le connessioni che non cercano.
- **Prima ricerca dopo l'avvio**: 304 ms, probabilmente perché l'indice si legge dal disco. Le successive restano sui 40 ms.

## Che cosa manca

- Una casella Gmail vera: i messaggi sintetici sono brevi e senza immagini, quindi i messaggi pesanti si apriranno più lentamente.
- Windows: nessuna misura.
- Quattro avvii e dodici messaggi bastano a vedere i problemi grossi, non le piccole differenze.

## Come ripeterle

```bash
cd src-tauri && cargo build --release --features synthetic --bin flymail
```

Con `FLYMAIL_SYNTHETIC=100000`, `FLYMAIL_DATA_DIR` e `FLYMAIL_KEYCHAIN_SERVICE` di prova, l'app riempie il database ed esce. La feature `synthetic` non è mai nelle release. Le misure del solo database sono in [fase-2-store.md](fase-2-store.md).
