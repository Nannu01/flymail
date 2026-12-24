//! p50/p95/p99 of what the user waits for, over many **different** folders pages and queries
//! (criterion measures one query many times; percentiles need variety). Prints a Markdown
//! table for `docs/perf/`.
//!
//! `cargo bench -p flymail-store --features synthetic --bench latency [-- <messages>]`
#![allow(
    clippy::unwrap_used,
    clippy::print_stdout,
    reason = "a command-line report"
)]

use std::time::{Duration, Instant};

use flymail_core::mail::Category;
use flymail_store::mail::{self, ThreadQuery};
use flymail_store::search::Search;
use flymail_store::synthetic::{self, NOW, Rng, rare_word};
use flymail_store::{DbKey, Store};

fn report(name: &str, mut times: Vec<Duration>) {
    times.sort();
    let p = |q: usize| times[(times.len() - 1) * q / 100].as_secs_f64() * 1000.0;
    println!(
        "| {name} | {} | {:.1} | {:.1} | {:.1} |",
        times.len(),
        p(50),
        p(95),
        p(99)
    );
}

async fn searches(store: &Store, name: &str, queries: Vec<String>) {
    let mut times = Vec::new();
    for q in queries {
        let start = Instant::now();
        store
            .read(move |c| Search::parse(&q, NOW).run(c, None, 100))
            .await
            .unwrap();
        times.push(start.elapsed());
    }
    report(name, times);
}

#[tokio::main]
async fn main() {
    let total = std::env::args()
        .skip(1)
        .find_map(|a| a.parse().ok())
        .unwrap_or(100_000);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("flymail.db");
    let store = Store::open(&path, &DbKey::from_bytes([3; 32])).unwrap();
    let start = Instant::now();
    let inbox = synthetic::fill(&store, total).await.unwrap();
    println!(
        "{total} messaggi scritti in {:.0} s\n",
        start.elapsed().as_secs_f64()
    );
    println!("| Operazione | Prove | p50 (ms) | p95 (ms) | p99 (ms) |\n|---|---|---|---|---|");
    lists(&store, inbox).await;
    all_searches(&store).await;
    let size = std::fs::metadata(&path).unwrap().len();
    println!("\nDatabase cifrato: {} MB", size / 1_048_576);
}

async fn lists(store: &Store, inbox: i64) {
    let mut rng = Rng::new(7);
    let page = move |category, unread_only, before| ThreadQuery {
        folders: vec![inbox],
        category,
        unread_only,
        before,
        limit: 200,
        ..ThreadQuery::default()
    };
    let mut open = Vec::new();
    let mut deep = Vec::new();
    let mut sections = Vec::new();
    for _ in 0..200 {
        let q = page(None, false, None);
        let start = Instant::now();
        store
            .read(move |c| mail::list_threads(c, &q))
            .await
            .unwrap();
        open.push(start.elapsed());

        let days = i64::try_from(rng.below(1000)).unwrap();
        let q = page(None, false, Some((NOW - days * 86_400_000, 0)));
        let start = Instant::now();
        store
            .read(move |c| mail::list_threads(c, &q))
            .await
            .unwrap();
        deep.push(start.elapsed());

        // The Smart Inbox: counts, four sections and the read group.
        let start = Instant::now();
        store
            .read(move |c| {
                mail::category_counts(c, &[inbox])?;
                for category in [
                    Category::People,
                    Category::Communications,
                    Category::Notifications,
                    Category::Newsletters,
                ] {
                    let q = ThreadQuery {
                        limit: 5,
                        ..page(Some(category), true, None)
                    };
                    mail::list_threads(c, &q)?;
                }
                Ok(())
            })
            .await
            .unwrap();
        sections.push(start.elapsed());
    }
    report("Apertura cartella (200 righe)", open);
    report("Pagina lontana (200 righe)", deep);
    report("Smart Inbox a sezioni", sections);
}

async fn all_searches(store: &Store) {
    let many = |f: &mut dyn FnMut(&mut Rng) -> String| {
        let mut rng = Rng::new(11);
        (0..200).map(|_| f(&mut rng)).collect::<Vec<_>>()
    };
    let common = [
        "fattura", "esame", "ordine", "riunione", "tesi", "bolletta", "treno", "accesso", "corso",
        "novità",
    ];
    searches(
        store,
        "Ricerca: parola rara",
        many(&mut |r| rare_word(r.below(20_000))),
    )
    .await;
    searches(
        store,
        "Ricerca: parola comune",
        many(&mut |r| common[r.below(common.len())].into()),
    )
    .await;
    searches(
        store,
        "Ricerca: prefisso di 2–4 lettere",
        many(&mut |r| {
            let w = common[r.below(common.len())];
            w.chars().take(2 + r.below(3)).collect()
        }),
    )
    .await;
    searches(
        store,
        "Ricerca: due parole comuni",
        many(&mut |r| {
            format!(
                "{} {}",
                common[r.below(common.len())],
                common[r.below(common.len())]
            )
        }),
    )
    .await;
    searches(
        store,
        "Ricerca: mittente e filtro",
        many(&mut |r| {
            let filters = [
                "has:attachment",
                "is:unread",
                "after:2025-06-01",
                "in:inbox",
            ];
            format!(
                "from:{} {}",
                ["mario", "anna", "luca", "servizio"][r.below(4)],
                filters[r.below(4)]
            )
        }),
    )
    .await;
    searches(
        store,
        "Ricerca: solo filtri",
        many(&mut |r| {
            [
                "is:unread",
                "has:pdf",
                "is:starred",
                "newer_than:1m",
                "label:Label_3",
            ][r.below(5)]
            .into()
        }),
    )
    .await;
}
