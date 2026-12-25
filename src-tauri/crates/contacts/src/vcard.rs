//! vCard files (CardDAV): reading contacts, and changing only what the user changed.

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use flymail_core::pim::{ContactFields, Labeled};
use flymail_core::vobject::{Component, Property, escape, split_structured};

/// The card in a file.
#[must_use]
pub fn open(text: &str) -> Option<Component> {
    Component::parse(text)
        .into_iter()
        .find(|c| c.name == "VCARD")
}

/// Lists of people are not contacts.
#[must_use]
pub fn is_group(card: &Component) -> bool {
    ["KIND", "X-ADDRESSBOOKSERVER-KIND"]
        .iter()
        .filter_map(|n| card.get(n))
        .any(|p| p.value.trim().eq_ignore_ascii_case("group"))
}

/// Apple's `_$!<Home>!$_`, or the user's own word.
fn plain_label(text: &str) -> String {
    let inner = text
        .strip_prefix("_$!<")
        .and_then(|t| t.strip_suffix(">!$_"));
    match inner {
        Some("Home") => "home".into(),
        Some("Work") => "work".into(),
        Some("Mobile") => "mobile".into(),
        Some("Other") => "other".into(),
        Some(other) => other.to_lowercase(),
        None => text.trim().to_owned(),
    }
}

fn label_of(p: &Property, card: &Component) -> String {
    if let Some(group) = &p.group
        && let Some(own) = card
            .all("X-ABLABEL")
            .find(|l| l.group.as_ref() == Some(group))
    {
        return plain_label(&own.to_text());
    }
    let types = p.types();
    let has = |t: &str| types.iter().any(|x| x == t);
    [
        ("cell", "mobile"),
        ("iphone", "mobile"),
        ("fax", "fax"),
        ("home", "home"),
        ("work", "work"),
        ("main", "main"),
        ("other", "other"),
    ]
    .iter()
    .find(|(t, _)| has(t))
    .map_or(String::new(), |(_, l)| (*l).to_owned())
}

fn labeled(card: &Component, name: &str, value: impl Fn(&Property) -> String) -> Vec<Labeled> {
    let mut all: Vec<(bool, Labeled)> = card
        .all(name)
        .map(|p| {
            let preferred = p.types().iter().any(|t| t == "pref") || p.param("PREF") == Some("1");
            (
                !preferred,
                Labeled {
                    label: label_of(p, card),
                    value: value(p),
                },
            )
        })
        .filter(|(_, l)| !l.value.is_empty())
        .collect();
    all.sort_by_key(|(rest, _)| *rest);
    all.into_iter().map(|(_, l)| l).collect()
}

fn simple(p: &Property) -> String {
    let text = p.to_text();
    let text = text.trim();
    text.strip_prefix("tel:").unwrap_or(text).to_owned()
}

/// The parts of an address on their lines: street, then postcode, town and region, then
/// country.
fn address(p: &Property) -> String {
    let parts = split_structured(&p.value);
    let part = |i: usize| parts.get(i).map_or("", |s| s.trim());
    let town = [part(5), part(3), part(4)]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    [part(0), part(1), part(2), &town, part(6)]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

/// `1990-05-31`, `19900531`, `--0531`, Apple's `1604-05-31` with no year.
fn birthday(text: &str) -> String {
    let date = text.trim().split('T').next().unwrap_or_default();
    let digits: String = date.chars().filter(char::is_ascii_digit).collect();
    let (year, rest) = match digits.len() {
        8 => digits.split_at(4),
        4 if date.starts_with("--") => ("", digits.as_str()),
        _ => return String::new(),
    };
    let (month, day) = rest.split_at(2);
    if year.is_empty() || year == "1604" {
        format!("--{month}-{day}")
    } else {
        format!("{year}-{month}-{day}")
    }
}

#[must_use]
pub fn read(card: &Component) -> ContactFields {
    let name = card
        .get("N")
        .map(|p| split_structured(&p.value))
        .unwrap_or_default();
    let part = |i: usize| name.get(i).map_or("", |s| s.trim()).to_owned();
    let mut given = [part(1), part(2)].join(" ").trim().to_owned();
    let family = part(0);
    if given.is_empty() && family.is_empty() && card.get("ORG").is_none() {
        card.text("FN")
            .unwrap_or_default()
            .trim()
            .clone_into(&mut given);
    }
    ContactFields {
        given_name: given,
        family_name: family,
        nickname: card.text("NICKNAME").unwrap_or_default(),
        organization: card
            .get("ORG")
            .map(|p| split_structured(&p.value).swap_remove(0))
            .unwrap_or_default(),
        job_title: card.text("TITLE").unwrap_or_default(),
        emails: labeled(card, "EMAIL", simple),
        phones: labeled(card, "TEL", simple),
        addresses: labeled(card, "ADR", address),
        birthday: card
            .get("BDAY")
            .map(|p| birthday(&p.value))
            .unwrap_or_default(),
        notes: card.text("NOTE").unwrap_or_default(),
    }
}

/// The picture of a card: in the card itself, or the address of it.
#[derive(Debug, PartialEq, Eq)]
pub enum Picture {
    Bytes(Vec<u8>),
    Url(String),
}

#[must_use]
pub fn picture(card: &Component) -> Option<Picture> {
    let p = card.get("PHOTO")?;
    let value = p.value.trim();
    if value.starts_with("https://") || value.starts_with("http://") {
        return Some(Picture::Url(value.to_owned()));
    }
    let data = match value.strip_prefix("data:") {
        Some(rest) => rest.split_once("base64,")?.1,
        None => value,
    };
    let clean: String = data
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '\\')
        .collect();
    let bytes = BASE64.decode(clean).ok()?;
    (!bytes.is_empty()).then_some(Picture::Bytes(bytes))
}

fn types_for(label: &str, name: &str) -> Option<&'static str> {
    Some(match (label, name) {
        ("home", _) => "HOME",
        ("work", _) => "WORK",
        ("mobile", "TEL") => "CELL",
        ("fax", "TEL") => "FAX",
        ("main", "TEL") => "MAIN",
        ("other", _) => "OTHER",
        _ => return None,
    })
}

/// Rewrites a list of the card. The values that stay keep their own properties.
fn set_list(
    card: &mut Component,
    name: &str,
    old: &[Labeled],
    new: &[Labeled],
    read: impl Fn(&Property) -> String,
    write: impl Fn(&str) -> Property,
) {
    let known: Vec<Property> = card.all(name).cloned().collect();
    let mut labels = Vec::new();
    let mut all = Vec::new();
    for (i, item) in new
        .iter()
        .filter(|l| !l.value.trim().is_empty())
        .enumerate()
    {
        let before = known.iter().find(|p| read(p) == item.value);
        if let Some(p) = before
            && old.contains(item)
        {
            all.push(p.clone());
            continue;
        }
        let mut p = before.cloned().unwrap_or_else(|| write(item.value.trim()));
        p.params.retain(|(n, v)| n != "TYPE" && v.is_some());
        p.group = None;
        if let Some(t) = types_for(&item.label, name) {
            p.set_param("TYPE", Some(t));
        } else if !item.label.trim().is_empty() {
            let group = format!("flymail{}{i}", name.to_lowercase());
            let mut l = Property::text("X-ABLabel", item.label.trim());
            l.group = Some(group.clone());
            labels.push(l);
            p.group = Some(group);
        }
        all.push(p);
    }
    let used: Vec<String> = all.iter().filter_map(|p| p.group.clone()).collect();
    let gone: Vec<String> = known
        .iter()
        .filter_map(|p| p.group.clone())
        .filter(|g| !used.contains(g))
        .collect();
    card.set(name, all);
    card.props.retain(|p| {
        p.group
            .as_ref()
            .is_none_or(|g| !gone.contains(g) || p.name == name)
    });
    card.props.extend(labels);
}

/// Writes in a card the differences between two versions of its fields.
pub fn apply(card: &mut Component, old: &ContactFields, new: &ContactFields) {
    if (&old.given_name, &old.family_name) != (&new.given_name, &new.family_name) {
        let mut parts = card
            .get("N")
            .map(|p| split_structured(&p.value))
            .unwrap_or_default();
        parts.resize(5, String::new());
        // The middle name is shown with the first one.
        new.family_name.trim().clone_into(&mut parts[0]);
        new.given_name.trim().clone_into(&mut parts[1]);
        parts[2].clear();
        let value = parts
            .iter()
            .map(|p| escape(p))
            .collect::<Vec<_>>()
            .join(";");
        card.set("N", [Property::new("N", value)]);
    }
    if old.display_name() != new.display_name() || card.get("FN").is_none() {
        card.set_text("FN", &new.display_name());
    }
    if old.organization != new.organization {
        let mut parts = card
            .get("ORG")
            .map_or_else(|| vec![String::new()], |p| split_structured(&p.value));
        new.organization.trim().clone_into(&mut parts[0]);
        let value = parts
            .iter()
            .map(|p| escape(p))
            .collect::<Vec<_>>()
            .join(";");
        let some = parts.iter().any(|p| !p.is_empty());
        card.set("ORG", some.then(|| Property::new("ORG", value)));
    }
    for (name, a, b) in [
        ("NICKNAME", &old.nickname, &new.nickname),
        ("TITLE", &old.job_title, &new.job_title),
        ("NOTE", &old.notes, &new.notes),
    ] {
        if a != b {
            card.set_text(name, b);
        }
    }
    if old.birthday != new.birthday {
        let p = (!new.birthday.is_empty()).then(|| match new.birthday.strip_prefix("--") {
            // vCard 3 has no birthdays without a year; Apple's way is understood by many.
            Some(rest) => {
                Property::new("BDAY", format!("1604-{rest}")).with("X-APPLE-OMIT-YEAR", "1604")
            }
            None => Property::new("BDAY", new.birthday.clone()),
        });
        card.set("BDAY", p);
    }
    if old.emails != new.emails {
        set_list(card, "EMAIL", &old.emails, &new.emails, simple, |v| {
            Property::text("EMAIL", v)
        });
    }
    if old.phones != new.phones {
        set_list(card, "TEL", &old.phones, &new.phones, simple, |v| {
            Property::text("TEL", v)
        });
    }
    if old.addresses != new.addresses {
        set_list(card, "ADR", &old.addresses, &new.addresses, address, |v| {
            // Typed by hand: everything in the street, on its lines.
            Property::new("ADR", format!(";;{};;;;", escape(v)))
        });
    }
}

#[must_use]
pub fn create(fields: &ContactFields, uid: &str) -> Component {
    let mut card = Component::new("VCARD");
    card.props = vec![
        Property::new("VERSION", "3.0"),
        Property::new("PRODID", "-//Flymail//Flymail//IT"),
        Property::text("UID", uid),
        Property::new("N", ";;;;"),
    ];
    apply(&mut card, &ContactFields::default(), fields);
    card
}

#[cfg(test)]
mod tests {
    use super::*;

    const CARD: &str = "BEGIN:VCARD\r\nVERSION:3.0\r\nN:Rossi;Anna;Maria;;\r\nFN:Anna Maria Rossi\r\n\
        ORG:Politecnico;Informatica\r\nEMAIL;TYPE=INTERNET;TYPE=HOME:anna@x.it\r\n\
        item1.EMAIL;TYPE=INTERNET;TYPE=pref:a.rossi@polito.it\r\nitem1.X-ABLabel:Ateneo\r\n\
        TEL;TYPE=CELL;X-MIO=1:+39 333 1\r\nADR;TYPE=HOME:;;Via Po 1;Torino;TO;10100;Italia\r\n\
        BDAY;X-APPLE-OMIT-YEAR=1604:1604-05-31\r\nPHOTO;ENCODING=b;TYPE=JPEG:aGk=\r\n\
        X-SOCIALPROFILE;TYPE=twitter:http://x.com/anna\r\nEND:VCARD\r\n";

    #[test]
    fn reads_a_card() {
        let card = open(CARD).unwrap();
        let f = read(&card);
        assert_eq!(f.given_name, "Anna Maria");
        assert_eq!(f.organization, "Politecnico");
        assert_eq!(
            f.emails[0].value, "a.rossi@polito.it",
            "the preferred one first"
        );
        assert_eq!(f.emails[0].label, "Ateneo");
        assert_eq!(f.emails[1].label, "home");
        assert_eq!(f.addresses[0].value, "Via Po 1\n10100 Torino TO\nItalia");
        assert_eq!(f.birthday, "--05-31");
        assert_eq!(picture(&card), Some(Picture::Bytes(b"hi".to_vec())));
        assert_eq!(birthday("19900531"), "1990-05-31");
        assert_eq!(birthday("boh"), "");
    }

    #[test]
    fn changes_only_what_changed() {
        let mut card = open(CARD).unwrap();
        let old = read(&card);
        let mut new = old.clone();
        new.family_name = "Rossi; Bruni".into();
        new.emails.remove(0);
        new.phones.push(Labeled {
            label: "Nonna".into(),
            value: "011 22".into(),
        });
        new.birthday = String::new();
        apply(&mut card, &old, &new);
        let text = card.to_string();
        assert!(text.contains("X-SOCIALPROFILE"));
        assert!(text.contains("TEL;TYPE=CELL;X-MIO=1:+39 333 1"));
        assert!(text.contains("ORG:Politecnico;Informatica"));
        assert!(!text.contains("Ateneo"), "{text}");
        assert!(!text.contains("BDAY"));
        assert_eq!(read(&open(&text).unwrap()), new);
    }

    #[test]
    fn a_new_card_reads_back_the_same() {
        let fields = ContactFields {
            given_name: "Luca".into(),
            organization: "Bar, Sport".into(),
            emails: vec![Labeled {
                label: "work".into(),
                value: "luca@x.it".into(),
            }],
            addresses: vec![Labeled {
                label: String::new(),
                value: "Via Roma 1\nTorino".into(),
            }],
            birthday: "2001-02-03".into(),
            notes: "a\nb".into(),
            ..ContactFields::default()
        };
        let text = create(&fields, "u").to_string();
        assert!(text.contains("FN:Luca"));
        assert_eq!(read(&open(&text).unwrap()), fields);
        assert!(is_group(
            &open("BEGIN:VCARD\nX-ADDRESSBOOKSERVER-KIND:group\nEND:VCARD").unwrap()
        ));
    }
}
