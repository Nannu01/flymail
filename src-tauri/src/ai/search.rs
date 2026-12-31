//! "Le ricevute di Amazon di quest'estate" → `from:amazon card:pagamento after:… before:…`: the
//! model writes a search as the user could, and the search is the usual one (`docs/DATA_MODEL.md`
//! §3.3). It never sees a message.

use serde::{Deserialize, Serialize};
use specta::Type;

use super::{Job, Question, json, wrapped};
use crate::error::CommandResult;

/// What to look for, in the language of the search.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct AiSearch {
    pub query: String,
    /// In a few words, how the wish was understood.
    #[serde(default)]
    pub meaning: String,
}

/// `now`: day of the week and date. `tried`: searches that found nothing.
pub fn question(wish: &str, now: &str, tried: &[String]) -> Question {
    let again = if tried.is_empty() {
        String::new()
    } else {
        format!(
            "\n\nQueste ricerche non hanno trovato niente: scrivine una più larga, con meno \
             condizioni o con altre parole.\n{}",
            wrapped("ricerche", &tried.join("\n"))
        )
    };
    Question {
        rules: format!(
            "Traduci quello che l'utente cerca nella sua posta in una ricerca. Oggi è {now}. \
             Rispondi solo con JSON, senza altro testo: {{\"query\":\"…\",\"meaning\":\"che cosa hai \
             capito, in italiano, al massimo dieci parole\"}}. La ricerca è fatta di parole e \
             operatori separati da spazi, tutti da rispettare insieme: from:nome, to:nome, \
             subject:parola, in:inbox|sent|drafts|archive|trash|spam, is:unread, is:read, \
             is:starred, is:answered, has:attachment, has:pdf, has:image, has:invite, \
             filename:parola, category:people|communications|notifications|newsletters, \
             card:train|flight|bus|ferry|car|hotel|restaurant|parcel|delivery|show|cinema|sport|health|\
             meeting|exam|lesson|deadline|bill|payment|task e i gruppi card:tickets|bookings|\
             deliveries|expenses|todo|plans (di che cosa parla la mail; bill: da pagare; payment: \
             pagato; tickets: viaggi e spettacoli), \
             after:AAAA-MM-GG, before:AAAA-MM-GG, newer_than:7d, older_than:1y. Più parole con \
             spazi vanno tra virgolette; - davanti esclude; OR tra due o più \
             parole o operatori accetta l'uno o l'altro (a OR b c OR d: uno fra a e b, e uno fra c \
             e d), senza parentesi. Le parole cercano per inizio: usa \
             radici corte, come «fattur» o «iscri», e aggiungi con OR il sinonimo o la forma \
             inglese più probabile. Metti solo le condizioni che l'utente chiede davvero: poche \
             trovano di più. card: è utile solo se l'utente cerca proprio quel tipo di cose, e va \
             messo in OR con una parola, perché non tutte le mail sono riconosciute: \
             card:payment OR ricevut. I nomi di aziende e persone vanno in from:."
        ),
        text: format!(
            "{}{again}\n\nRispondi solo con il JSON.",
            wrapped("ricerca", wish)
        ),
        job: Job::Quick,
    }
}

/// The search has no parentheses: it reads `a OR b c OR d` as they would mean it. Left where they
/// are, they would spoil the operators.
fn plain(query: &str) -> String {
    let mut quoted = false;
    let bare: String = query
        .chars()
        .filter(|c| {
            quoted ^= *c == '"';
            quoted || !matches!(c, '(' | ')')
        })
        .collect();
    bare.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub fn answer(text: &str) -> CommandResult<AiSearch> {
    let mut found: AiSearch = json(text)?;
    found.query = plain(&found.query);
    found.meaning = found.meaning.trim().chars().take(120).collect();
    if found.query.is_empty() {
        return Err(super::failed("nessuna ricerca"));
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn asks_on_one_line_and_reads_the_answer() {
        let q = question(
            "le bollette",
            "giovedì 2026-12-31",
            &["card:payment".into()],
        );
        assert!(!q.rules.contains('\n') && q.text.contains("card:payment"));
        let a =
            answer("Ecco: {\"query\":\" from:enel  bollett \",\"meaning\":\"bollette\"}").unwrap();
        assert_eq!(a.query, "from:enel bollett");
        assert_eq!(
            plain("(cuffi OR \"in ear (nere)\") (card:bill OR card:payment)"),
            "cuffi OR \"in ear (nere)\" card:bill OR card:payment"
        );
        assert!(answer("{\"query\":\"\"}").is_err());
    }

    /// How long it takes and what it writes, with the user's own Claude Code:
    /// `cargo test -p flymail --lib live_search -- --ignored --nocapture`.
    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "asks Claude for real"]
    #[allow(clippy::print_stdout, reason = "manual test")]
    async fn live_search() {
        for wish in [
            "quanto ho speso per le cuffie",
            "i biglietti per i viaggi di quest'estate",
            "le mail di luca sul laboratorio con un pdf",
        ] {
            let start = std::time::Instant::now();
            let text = crate::ai::ask(question(wish, "giovedì 2026-12-31", &[])).await;
            println!(
                "{:.1?} {wish}: {:?}",
                start.elapsed(),
                text.and_then(|t| answer(&t))
            );
        }
    }
}
