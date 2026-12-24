# Prestazioni dello store — fase 2

**Data**: 2026-12-24 · **Macchina**: Apple M1, 16 GB, macOS 26.0 · **Build**: profilo `bench` (ottimizzato)

**Dati**: 100.000 messaggi sintetici (`crates/store/src/synthetic.rs`), database cifrato con SQLCipher di 289 MB, scritto in 33 s. La cache del sistema operativo è calda: è la situazione di chi usa l'app, non quella del primo avvio dopo l'accensione.

## Latenze per percentile

`cargo bench -p flymail-store --features synthetic --bench latency`

Ogni riga usa cartelle, pagine o parole **diverse** tra loro: un benchmark che ripete la stessa ricerca non direbbe nulla sul 95° percentile.

| Operazione | p50 (ms) | p95 (ms) | p99 (ms) | Limite p95 |
|---|---|---|---|---|
| Apertura di una cartella | 0,6 | 0,6 | 0,6 | 100 |
| Pagina lontana di una cartella | 1,1 | 3,7 | 4,5 | 100 |
| Smart Inbox a sezioni (tutte le query) | 10,6 | 10,7 | 10,8 | 100 |
| Ricerca: parola rara | 7,2 | 9,2 | 10,2 | 50 |
| Ricerca: parola comune | 37,3 | 40,9 | 44,6 | 50 |
| Ricerca: prefisso | 37,1 | 43,2 | 55,3 | 50 |
| Ricerca: due parole | 24,4 | 42,4 | 43,5 | 50 |
| Ricerca: mittente e filtro | 9,4 | 36,1 | 37,0 | 50 |
| Ricerca: solo filtri | 23,8 | 29,6 | 31,1 | 50 |

Tutti i limiti del criterio 7 sono rispettati. Il margine più stretto è quello dei prefissi molto comuni (43 ms al p95, 55 al p99): il costo cresce con il numero di messaggi trovati, quindi con caselle molto più grandi di 100.000 messaggi il limite di 50 ms non è garantito.

## Criterion

`cargo bench -p flymail-store --features synthetic --bench mail`

Una ricerca sola ripetuta 100 volte, per accorgersi delle regressioni. Intervallo di confidenza al 95% della media.

| Benchmark | Minimo | Stima | Massimo |
|---|---|---|---|
| `open_folder_200` | 575,5 µs | 576,3 µs | 576,9 µs |
| `search_common_word` | 34,6 ms | 35,0 ms | 35,7 ms |
| `search_prefix` | 33,4 ms | 33,8 ms | 34,4 ms |
| `search_two_words` | 9,3 ms | 9,4 ms | 9,4 ms |
| `search_sender_and_filter` | 8,0 ms | 8,0 ms | 8,1 ms |
| `search_unread` | 29,3 ms | 29,4 ms | 29,6 ms |

## Cosa non misura

Solo il database: non comprende il passaggio da Rust al WebView né il disegno della lista.
