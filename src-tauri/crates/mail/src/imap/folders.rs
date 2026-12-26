//! Which folder is which: roles from SPECIAL-USE (RFC 6154), or from the name for the servers
//! that do not tell.

use flymail_store::imap::FolderSpec;

use super::{Listed, decode_utf7};
use crate::gmail::convert::ALL_MAIL;

/// `(remote id, role, attribute, Italian name, known names)`. The ids are Gmail's, so the rest
/// of the app does not tell the accounts apart.
type Role = (
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    &'static [&'static str],
);

const ROLES: [Role; 5] = [
    (
        "SENT",
        "sent",
        "\\Sent",
        "Inviati",
        &[
            "sent",
            "sent messages",
            "sent items",
            "sent mail",
            "inviati",
            "inviata",
            "posta inviata",
            "elementi inviati",
            "messaggi inviati",
        ],
    ),
    (
        "DRAFT",
        "drafts",
        "\\Drafts",
        "Bozze",
        &["drafts", "draft", "bozze", "bozza"],
    ),
    (
        "TRASH",
        "trash",
        "\\Trash",
        "Cestino",
        &[
            "trash",
            "deleted messages",
            "deleted items",
            "deleted",
            "bin",
            "cestino",
            "posta eliminata",
            "elementi eliminati",
            "eliminati",
        ],
    ),
    (
        "SPAM",
        "spam",
        "\\Junk",
        "Spam",
        &[
            "junk",
            "spam",
            "junk e-mail",
            "junk email",
            "bulk mail",
            "posta indesiderata",
            "indesiderata",
        ],
    ),
    (
        "ARCHIVE",
        "archive",
        "\\Archive",
        "Archivio",
        &["archive", "archives", "archivio", "archivia", "archiviati"],
    ),
];

/// Name for a folder the server does not have, when it is needed.
#[must_use]
pub fn name_to_create(remote_id: &str) -> &'static str {
    match remote_id {
        "SENT" => "Sent",
        "DRAFT" => "Drafts",
        "TRASH" => "Trash",
        "SPAM" => "Junk",
        _ => "Archive",
    }
}

/// Prefix of the user's folders, for the servers that want them all inside the inbox.
#[must_use]
pub fn prefix(listed: &[Listed]) -> String {
    let mut others = listed
        .iter()
        .filter(|l| !l.raw_name.eq_ignore_ascii_case("INBOX"))
        .peekable();
    let Some(delimiter) = others.peek().and_then(|l| l.delimiter.clone()) else {
        return String::new();
    };
    let inside = format!("INBOX{delimiter}");
    if others.all(|l| starts_with(&l.raw_name, &inside)) {
        inside
    } else {
        String::new()
    }
}

fn starts_with(name: &str, prefix: &str) -> bool {
    name.get(..prefix.len())
        .is_some_and(|start| start.eq_ignore_ascii_case(prefix))
}

/// Path without the prefix, readable, with `/` between the levels.
fn readable(l: &Listed, prefix: &str) -> String {
    let name = if !prefix.is_empty() && starts_with(&l.raw_name, prefix) {
        &l.raw_name[prefix.len()..]
    } else {
        &l.raw_name
    };
    let name = decode_utf7(name);
    match l.delimiter.as_deref() {
        Some(d) if d != "/" => name.replace(d, "/"),
        _ => name,
    }
}

/// The folders to show for what the server lists, with those the app needs even if missing.
#[must_use]
pub fn plan(listed: &[Listed]) -> Vec<FolderSpec> {
    let prefix = prefix(listed);
    let usable: Vec<&Listed> = listed
        .iter()
        .filter(|l| !l.has("\\Noselect") && !l.has("\\NonExistent"))
        // Views over other folders: their messages are already elsewhere.
        .filter(|l| !l.has("\\All") && !l.has("\\Flagged") && !l.has("\\Important"))
        // Not mail: what the user's devices tell each other.
        .filter(|l| readable(l, &prefix) != crate::devices::FOLDER)
        .collect();
    let mut out = vec![FolderSpec {
        remote_id: "INBOX".into(),
        path: Some(
            usable
                .iter()
                .find(|l| l.raw_name.eq_ignore_ascii_case("INBOX"))
                .map_or_else(|| "INBOX".to_owned(), |l| l.raw_name.clone()),
        ),
        name: "Posta in arrivo".into(),
        role: "inbox".into(),
    }];
    let mut taken: Vec<&str> = Vec::new();
    for (remote_id, role, attribute, name, known) in ROLES {
        let free = |l: &&&Listed| {
            !taken.contains(&l.raw_name.as_str()) && !l.raw_name.eq_ignore_ascii_case("INBOX")
        };
        let found = usable
            .iter()
            .filter(free)
            .find(|l| l.has(attribute))
            .or_else(|| {
                known.iter().find_map(|k| {
                    usable
                        .iter()
                        .filter(free)
                        .find(|l| readable(l, &prefix).to_lowercase() == *k)
                })
            });
        if let Some(l) = found {
            taken.push(&l.raw_name);
        }
        out.push(FolderSpec {
            remote_id: remote_id.into(),
            path: found.map(|l| l.raw_name.clone()),
            name: name.into(),
            role: role.into(),
        });
    }
    for l in &usable {
        if taken.contains(&l.raw_name.as_str()) || l.raw_name.eq_ignore_ascii_case("INBOX") {
            continue;
        }
        out.push(FolderSpec {
            remote_id: format!("f:{}", l.raw_name),
            path: Some(l.raw_name.clone()),
            name: readable(l, &prefix),
            role: "custom".into(),
        });
    }
    for (remote_id, role, name) in [
        ("STARRED", "starred", "Speciali"),
        (ALL_MAIL, "all", "Tutti i messaggi"),
    ] {
        out.push(FolderSpec {
            remote_id: remote_id.into(),
            path: None,
            name: name.into(),
            role: role.into(),
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn listed(name: &str, delimiter: &str, attributes: &[&str]) -> Listed {
        Listed {
            raw_name: name.into(),
            delimiter: Some(delimiter.into()),
            attributes: attributes.iter().map(|&a| a.to_owned()).collect(),
        }
    }

    fn path(plan: &[FolderSpec], id: &str) -> Option<String> {
        plan.iter()
            .find(|f| f.remote_id == id)
            .unwrap()
            .path
            .clone()
    }

    #[test]
    fn roles_from_attributes_come_before_names() {
        let p = plan(&[
            listed("INBOX", "/", &[]),
            listed("Sent", "/", &[]),
            listed("Sent Messages", "/", &["\\Sent"]),
            listed("Deleted Messages", "/", &["\\Trash"]),
            listed("Tutto", "/", &["\\All"]),
            listed("Archivi", "/", &["\\Noselect", "\\HasChildren"]),
        ]);
        assert_eq!(path(&p, "SENT").as_deref(), Some("Sent Messages"));
        assert_eq!(path(&p, "TRASH").as_deref(), Some("Deleted Messages"));
        assert_eq!(path(&p, "ARCHIVE"), None);
        assert_eq!(path(&p, "f:Sent").as_deref(), Some("Sent"));
        assert!(!p.iter().any(|f| f.name == "Tutto" || f.name == "Archivi"));
    }

    #[test]
    fn folders_inside_the_inbox_and_italian_names() {
        let list = [
            listed("INBOX", ".", &[]),
            listed("INBOX.Posta inviata", ".", &[]),
            listed("INBOX.Cestino", ".", &[]),
            listed("INBOX.Universit&AOA-.Esami", ".", &[]),
        ];
        assert_eq!(prefix(&list), "INBOX.");
        let p = plan(&list);
        assert_eq!(path(&p, "SENT").as_deref(), Some("INBOX.Posta inviata"));
        assert_eq!(path(&p, "TRASH").as_deref(), Some("INBOX.Cestino"));
        assert!(p.iter().any(|f| f.name == "Università/Esami"));
        assert_eq!(prefix(&[listed("INBOX", ".", &[])]), "");
    }
}
