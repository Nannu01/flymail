//! Smart Inbox classifier (`docs/ARCHITECTURE.md` §4.7): local, rule based, explainable.
//!
//! Order: what the user corrected in a message like this → user rule → what the user corrected
//! for this sender → provider category (Gmail) → header heuristics → People. The first answer
//! wins and comes with a short reason, shown by "Perché è qui?".

use flymail_core::mail::{Category, CategorySource};
use flymail_store::lessons::{self, Lesson};

use crate::headers::Headers;

/// What the classifier knows about one incoming message.
#[derive(Debug, Clone, Copy)]
pub struct Input<'a> {
    pub headers: &'a Headers,
    /// Provider labels (Gmail `CATEGORY_*`), if any.
    pub provider_labels: &'a [String],
    /// Address of the account that received it (`s123@studenti.polito.it`).
    pub account_email: &'a str,
    /// A user rule matching sender, domain or list, with its description.
    pub rule: Option<(Category, &'a str)>,
    /// What the user corrected for this sender, the latest first. A rule set later deletes it.
    pub lessons: &'a [Lesson],
    /// How many times the user wrote to the sender.
    pub sent_to_sender: i64,
    /// The message replies to one the user sent.
    pub replies_to_me: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Decision {
    pub category: Category,
    pub source: CategorySource,
    pub reason: String,
}

fn decide(category: Category, source: CategorySource, reason: impl Into<String>) -> Decision {
    Decision {
        category,
        source,
        reason: reason.into(),
    }
}

const NOREPLY_PARTS: &[&str] = &[
    "noreply",
    "no-reply",
    "no_reply",
    "donotreply",
    "do-not-reply",
    "notification",
    "notifications",
    "notifiche",
    "alert",
    "alerts",
    "mailer-daemon",
    "postmaster",
    "account",
    "accounts",
    "security",
    "verify",
    "info-noreply",
    "automated",
];

/// Words that mark a transactional subject (Italian and English).
const TRANSACTIONAL: &[&str] = &[
    "ordine",
    "order",
    "spedizione",
    "spedito",
    "shipped",
    "shipping",
    "consegna",
    "delivery",
    "codice",
    "code",
    "verifica",
    "verify",
    "verification",
    "ricevuta",
    "receipt",
    "fattura",
    "invoice",
    "accesso",
    "login",
    "sign-in",
    "password",
    "pagamento",
    "payment",
    "conferma",
    "confirm",
    "prenotazione",
    "booking",
    "biglietto",
    "ticket",
    "notifica",
    "avviso di sicurezza",
    "security alert",
];

fn local_part(email: &str) -> String {
    email.split('@').next().unwrap_or_default().to_lowercase()
}

fn domain(email: &str) -> String {
    email
        .rsplit_once('@')
        .map(|(_, d)| d.to_lowercase())
        .unwrap_or_default()
}

/// `studenti.polito.it` and `polito.it` share the organisation `polito.it`.
fn organisation(domain: &str) -> String {
    let parts: Vec<&str> = domain.split('.').collect();
    if parts.len() >= 2 {
        parts[parts.len() - 2..].join(".")
    } else {
        domain.to_owned()
    }
}

fn is_noreply(email: &str) -> bool {
    let local = local_part(email);
    NOREPLY_PARTS.iter().any(|p| {
        local == *p
            || local.starts_with(&format!("{p}."))
            || local.starts_with(&format!("{p}-"))
            || local.starts_with(&format!("{p}+"))
            || local.ends_with(&format!("-{p}"))
            || local.ends_with(&format!(".{p}"))
    }) || local.contains("noreply")
        || local.contains("no-reply")
}

fn transactional_subject(subject: &str) -> bool {
    let s = subject.to_lowercase();
    TRANSACTIONAL.iter().any(|w| {
        s.split(|c: char| !c.is_alphanumeric() && c != '-')
            .any(|token| token == *w)
            || (w.contains(' ') && s.contains(w))
    })
}

#[must_use]
pub fn classify(input: &Input<'_>) -> Decision {
    use CategorySource::Rule;

    if let Some(category) = lessons::by_subject(input.lessons, &input.headers.subject) {
        return decide(category, Rule, "learned:subject");
    }
    if let Some((category, why)) = input.rule {
        return decide(category, Rule, format!("rule:{why}"));
    }
    let automatic = automatic(input);
    match lessons::by_sender(input.lessons, automatic.category) {
        Some(category) if category != automatic.category => {
            decide(category, Rule, "learned:sender")
        }
        _ => automatic,
    }
}

/// Without what the user said.
fn automatic(input: &Input<'_>) -> Decision {
    use Category::{Communications, Newsletters, Notifications, People};
    use CategorySource::{Heuristic, Provider};

    let h = input.headers;
    let sender = h
        .from
        .as_ref()
        .map(|a| a.email.as_str())
        .unwrap_or_default();
    let automated_header = h.auto_submitted.as_deref().is_some_and(|v| v != "no");
    let bulk_precedence = matches!(h.precedence.as_deref(), Some("bulk" | "list" | "junk"));
    let noreply = is_noreply(sender);
    let unsubscribe = h.list_unsubscribe.is_some();
    let discussion_list = h.list_id.is_some() && h.list_post;

    // People signals are checked before the provider category: Gmail files many personal
    // replies under Updates or Forums.
    let personal = (input.sent_to_sender > 0 || input.replies_to_me)
        && !automated_header
        && !noreply
        && !(unsubscribe && bulk_precedence);
    if personal {
        let why = if input.replies_to_me {
            "heuristic:reply-to-you"
        } else {
            "heuristic:you-wrote-to-sender"
        };
        return decide(People, Heuristic, why);
    }

    for label in input.provider_labels {
        let category = match label.as_str() {
            "CATEGORY_PERSONAL" => People,
            "CATEGORY_FORUMS" => Communications,
            "CATEGORY_UPDATES" | "CATEGORY_SOCIAL" => Notifications,
            "CATEGORY_PROMOTIONS" => Newsletters,
            _ => continue,
        };
        // Gmail's "Personal" is its default bucket: trust it only without contrary signals.
        if category == People && (unsubscribe || automated_header || noreply || h.list_id.is_some())
        {
            break;
        }
        return decide(category, Provider, format!("provider:{label}"));
    }

    if unsubscribe
        && !discussion_list
        && (bulk_precedence || h.bulk_platform || noreply || h.list_id.is_some())
    {
        return decide(Newsletters, Heuristic, "heuristic:unsubscribe+bulk");
    }

    let recipients = h.to.len() + h.cc.len();
    let same_org = !sender.is_empty()
        && organisation(&domain(sender)) == organisation(&domain(input.account_email));
    if discussion_list {
        return decide(Communications, Heuristic, "heuristic:mailing-list");
    }
    if h.list_id.is_some() && !unsubscribe {
        return decide(Communications, Heuristic, "heuristic:list-id");
    }

    if automated_header {
        return decide(Notifications, Heuristic, "heuristic:auto-submitted");
    }
    if same_org && (recipients >= 5 || h.to.is_empty() || bulk_precedence) {
        return decide(
            Communications,
            Heuristic,
            "heuristic:organisation-broadcast",
        );
    }
    if noreply {
        return decide(Notifications, Heuristic, "heuristic:noreply-sender");
    }
    if transactional_subject(&h.subject) && !unsubscribe {
        return decide(Notifications, Heuristic, "heuristic:transactional-subject");
    }
    if unsubscribe {
        return decide(Newsletters, Heuristic, "heuristic:unsubscribe");
    }
    if bulk_precedence || h.bulk_platform {
        return decide(Newsletters, Heuristic, "heuristic:bulk");
    }
    if recipients >= 5 || h.to.is_empty() {
        return decide(Communications, Heuristic, "heuristic:many-recipients");
    }
    decide(People, Heuristic, "heuristic:no-automation-signals")
}

#[cfg(test)]
mod tests {
    use flymail_core::mail::Address;

    use super::*;

    fn a(email: &str) -> Address {
        Address {
            name: None,
            email: email.into(),
        }
    }

    fn base(from: &str) -> Headers {
        Headers {
            subject: "Ciao".into(),
            from: Some(a(from)),
            to: vec![a("me@gmail.com")],
            ..Headers::default()
        }
    }

    fn run(h: &Headers, labels: &[&str], sent: i64) -> Category {
        let labels: Vec<String> = labels.iter().map(|s| (*s).to_owned()).collect();
        classify(&Input {
            headers: h,
            provider_labels: &labels,
            account_email: "s123@studenti.polito.it",
            rule: None,
            lessons: &[],
            sent_to_sender: sent,
            replies_to_me: false,
        })
        .category
    }

    #[test]
    fn people() {
        assert_eq!(run(&base("mario@gmail.com"), &[], 0), Category::People);
        // Gmail calls it Updates, but I write to this person.
        assert_eq!(
            run(&base("prof@polito.it"), &["CATEGORY_UPDATES"], 3),
            Category::People
        );
    }

    #[test]
    fn newsletters() {
        let mut h = base("newsletter@ilpost.it");
        h.list_unsubscribe = Some("<https://x/u>".into());
        h.bulk_platform = true;
        assert_eq!(run(&h, &[], 0), Category::Newsletters);
        assert_eq!(
            run(&base("offerte@shop.it"), &["CATEGORY_PROMOTIONS"], 0),
            Category::Newsletters
        );
    }

    #[test]
    fn notifications() {
        let mut h = base("noreply@github.com");
        assert_eq!(run(&h, &[], 0), Category::Notifications);
        h = base("ordini@amazon.it");
        h.subject = "Il tuo ordine è stato spedito".into();
        assert_eq!(run(&h, &[], 0), Category::Notifications);
        h = base("robot@service.it");
        h.auto_submitted = Some("auto-generated".into());
        assert_eq!(run(&h, &[], 0), Category::Notifications);
    }

    #[test]
    fn communications() {
        let mut h = base("comunicazioni@polito.it");
        h.to = vec![];
        assert_eq!(run(&h, &[], 0), Category::Communications);
        h = base("someone@lists.example.org");
        h.list_id = Some("dev.example.org".into());
        h.list_post = true;
        h.list_unsubscribe = Some("<mailto:x>".into());
        assert_eq!(run(&h, &[], 0), Category::Communications);
    }

    #[test]
    fn rules_win_and_explain_themselves() {
        let h = base("mario@gmail.com");
        let d = classify(&Input {
            headers: &h,
            provider_labels: &[],
            account_email: "me@gmail.com",
            rule: Some((Category::Newsletters, "sender:mario@gmail.com")),
            lessons: &[],
            sent_to_sender: 10,
            replies_to_me: true,
        });
        assert_eq!(d.category, Category::Newsletters);
        assert_eq!(d.source, CategorySource::Rule);
        assert_eq!(d.reason, "rule:sender:mario@gmail.com");
    }

    #[test]
    fn learns_from_corrections() {
        let lesson = |subject: &str, category, was| Lesson {
            id: 1,
            sender: "noreply@github.com".into(),
            subject: lessons::subject_words(subject),
            category,
            was: Some(was),
            created_at: 0,
        };
        let learned = [lesson(
            "Security alert digest",
            Category::Newsletters,
            Category::Notifications,
        )];
        let run = |subject: &str, rule| {
            let mut h = base("noreply@github.com");
            h.subject = subject.into();
            let d = classify(&Input {
                headers: &h,
                provider_labels: &[],
                account_email: "me@gmail.com",
                rule,
                lessons: &learned,
                sent_to_sender: 0,
                replies_to_me: false,
            });
            (d.category, d.reason)
        };
        assert_eq!(
            run("Security alert digest, week 12", None),
            (Category::Newsletters, "learned:subject".into())
        );
        assert_eq!(
            run("Welcome", None),
            (Category::Newsletters, "learned:sender".into())
        );
        // "Always" for the sender holds, except for what is just like the correction.
        let always = Some((Category::Communications, "sender:noreply@github.com"));
        assert_eq!(run("Welcome", always).0, Category::Communications);
        assert_eq!(
            run("Security alert digest", always).0,
            Category::Newsletters
        );
    }
}
