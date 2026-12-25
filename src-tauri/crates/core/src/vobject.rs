//! The text format iCalendar (RFC 5545) and vCard (RFC 6350) share: folded lines
//! `NAME;PARAM=value:text` inside `BEGIN`/`END` blocks.
//!
//! What is not understood is kept as it is, so that changing the title of an event does not
//! lose what another program wrote in it.

use std::fmt::Write as _;

/// Blocks inside blocks: real files stop at three.
const MAX_DEPTH: usize = 8;

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Property {
    /// `item1` in `item1.TEL:…` (vCard).
    pub group: Option<String>,
    /// Upper case.
    pub name: String,
    /// Names in upper case; values as written, quotes included. vCard 2.1 has bare names.
    pub params: Vec<(String, Option<String>)>,
    /// As written, still escaped.
    pub value: String,
}

impl Property {
    #[must_use]
    pub fn new(name: &str, value: impl Into<String>) -> Self {
        Self {
            name: name.to_owned(),
            value: value.into(),
            ..Self::default()
        }
    }

    /// A property whose value is free text.
    #[must_use]
    pub fn text(name: &str, value: &str) -> Self {
        Self::new(name, escape(value))
    }

    #[must_use]
    pub fn with(mut self, param: &str, value: &str) -> Self {
        self.set_param(param, Some(value));
        self
    }

    /// The value of a parameter, without quotes.
    #[must_use]
    pub fn param(&self, name: &str) -> Option<&str> {
        self.params
            .iter()
            .find(|(n, _)| n == name)
            .and_then(|(_, v)| v.as_deref())
            .map(|v| v.trim_matches('"'))
    }

    /// Sets or removes a parameter.
    pub fn set_param(&mut self, name: &str, value: Option<&str>) {
        self.params.retain(|(n, _)| n != name);
        if let Some(v) = value {
            // A quote cannot be written inside a parameter at all.
            let clean: String = v.chars().filter(|c| *c != '"' && !c.is_control()).collect();
            let quoted = if clean.contains([':', ';', ',']) {
                format!("\"{clean}\"")
            } else {
                clean
            };
            self.params.push((name.to_owned(), Some(quoted)));
        }
    }

    /// Every word of the `TYPE` parameters, lower case: `TYPE=HOME,voice`, or vCard 2.1 `HOME`.
    #[must_use]
    pub fn types(&self) -> Vec<String> {
        self.params
            .iter()
            .filter_map(|(n, v)| match v {
                Some(v) if n == "TYPE" => Some(v.as_str()),
                None => Some(n.as_str()),
                _ => None,
            })
            .flat_map(|v| v.split(','))
            .map(|t| t.trim_matches('"').to_lowercase())
            .collect()
    }

    /// The value as free text.
    #[must_use]
    pub fn to_text(&self) -> String {
        unescape(&self.value)
    }

    fn write(&self, out: &mut String) {
        let mut line = String::with_capacity(self.value.len() + 32);
        if let Some(g) = &self.group {
            let _ = write!(line, "{g}.");
        }
        line.push_str(&self.name);
        for (n, v) in &self.params {
            let _ = match v {
                Some(v) => write!(line, ";{n}={v}"),
                None => write!(line, ";{n}"),
            };
        }
        line.push(':');
        // A value never starts a line of its own.
        line.extend(self.value.chars().filter(|c| !matches!(c, '\r' | '\n')));
        fold(&line, out);
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Component {
    /// Upper case: `VEVENT`, `VCARD`…
    pub name: String,
    pub props: Vec<Property>,
    pub children: Vec<Component>,
}

impl Component {
    #[must_use]
    pub fn new(name: &str) -> Self {
        Self {
            name: name.to_owned(),
            ..Self::default()
        }
    }

    /// Every top-level block of a file. Broken lines are skipped.
    #[must_use]
    pub fn parse(text: &str) -> Vec<Self> {
        let mut done = Vec::new();
        let mut open: Vec<Self> = Vec::new();
        for line in unfold(text) {
            let Some(p) = parse_line(&line) else { continue };
            match p.name.as_str() {
                "BEGIN" if open.len() < MAX_DEPTH => {
                    open.push(Self::new(&p.value.trim().to_uppercase()));
                }
                "END" => {
                    let Some(closed) = open.pop() else { continue };
                    match open.last_mut() {
                        Some(parent) => parent.children.push(closed),
                        None => done.push(closed),
                    }
                }
                _ => {
                    if let Some(c) = open.last_mut() {
                        c.props.push(p);
                    }
                }
            }
        }
        done
    }

    #[must_use]
    pub fn get(&self, name: &str) -> Option<&Property> {
        self.props.iter().find(|p| p.name == name)
    }

    pub fn all<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a Property> {
        self.props.iter().filter(move |p| p.name == name)
    }

    /// The free text of a property; `None` if missing or blank.
    #[must_use]
    pub fn text(&self, name: &str) -> Option<String> {
        self.get(name)
            .map(Property::to_text)
            .filter(|t| !t.trim().is_empty())
    }

    /// Replaces every property with this name, in the place of the first.
    pub fn set(&mut self, name: &str, new: impl IntoIterator<Item = Property>) {
        let at = self
            .props
            .iter()
            .position(|p| p.name == name)
            .unwrap_or(self.props.len());
        self.props.retain(|p| p.name != name);
        for (i, p) in new.into_iter().enumerate() {
            self.props.insert(at + i, p);
        }
    }

    /// Writes a text property, or removes it if there is no text.
    pub fn set_text(&mut self, name: &str, value: &str) {
        let p = (!value.trim().is_empty()).then(|| Property::text(name, value));
        self.set(name, p);
    }

    fn write(&self, out: &mut String) {
        let _ = write!(out, "BEGIN:{}\r\n", self.name);
        for p in &self.props {
            p.write(out);
        }
        for c in &self.children {
            c.write(out);
        }
        let _ = write!(out, "END:{}\r\n", self.name);
    }
}

impl std::fmt::Display for Component {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut out = String::new();
        self.write(&mut out);
        f.write_str(&out)
    }
}

/// Joins the lines continued with a space or a tab.
fn unfold(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for line in text.split('\n') {
        let line = line.strip_suffix('\r').unwrap_or(line);
        match (line.strip_prefix([' ', '\t']), out.last_mut()) {
            (Some(rest), Some(last)) => last.push_str(rest),
            _ => out.push(line.to_owned()),
        }
    }
    out
}

/// At most 75 bytes per line, never in the middle of a character.
fn fold(line: &str, out: &mut String) {
    let mut width = 0;
    for c in line.chars() {
        if width + c.len_utf8() > 75 {
            out.push_str("\r\n ");
            width = 1;
        }
        out.push(c);
        width += c.len_utf8();
    }
    out.push_str("\r\n");
}

fn parse_line(line: &str) -> Option<Property> {
    // The first colon outside quotes ends the name and its parameters.
    let mut quoted = false;
    let mut cuts = Vec::new();
    let mut end = None;
    for (i, c) in line.char_indices() {
        match c {
            '"' => quoted = !quoted,
            ';' if !quoted => cuts.push(i),
            ':' if !quoted => {
                end = Some(i);
                break;
            }
            _ => {}
        }
    }
    let end = end?;
    let mut parts = Vec::with_capacity(cuts.len() + 1);
    let mut from = 0;
    for cut in cuts {
        parts.push(&line[from..cut]);
        from = cut + 1;
    }
    parts.push(&line[from..end]);
    let mut parts = parts.into_iter();
    let full = parts.next()?.trim();
    let (group, name) = match full.split_once('.') {
        Some((g, n)) => (Some(g.to_owned()), n),
        None => (None, full),
    };
    if name.is_empty() {
        return None;
    }
    Some(Property {
        group,
        name: name.to_uppercase(),
        params: parts
            .filter(|p| !p.is_empty())
            .map(|p| match p.split_once('=') {
                Some((n, v)) => (n.trim().to_uppercase(), Some(v.to_owned())),
                None => (p.trim().to_uppercase(), None),
            })
            .collect(),
        value: line[end + 1..].to_owned(),
    })
}

#[must_use]
pub fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            ';' => out.push_str("\\;"),
            ',' => out.push_str("\\,"),
            '\n' => out.push_str("\\n"),
            '\r' => {}
            c => out.push(c),
        }
    }
    out
}

#[must_use]
pub fn unescape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n' | 'N') => out.push('\n'),
            Some(c) => out.push(c),
            None => out.push('\\'),
        }
    }
    out
}

/// The parts of a structured value (`N`, `ADR`, `ORG`), split at the semicolons not escaped.
#[must_use]
pub fn split_structured(value: &str) -> Vec<String> {
    let mut out = vec![String::new()];
    let mut escaped = false;
    for c in value.chars() {
        if c == ';' && !escaped {
            out.push(String::new());
            continue;
        }
        escaped = c == '\\' && !escaped;
        if let Some(last) = out.last_mut() {
            last.push(c);
        }
    }
    out.iter().map(|p| unescape(p)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_and_writes_back_what_it_does_not_know() {
        let text = "BEGIN:VCALENDAR\r\nX-WR-NAME:Lavoro\r\nBEGIN:VEVENT\r\n\
            SUMMARY;LANGUAGE=it:Riunione\\, prima\\nparte\r\n\
            ATTENDEE;CN=\"Rossi; Anna\";PARTSTAT=ACCEPTED:mailto:anna@x.it\r\n\
            X-SCONOSCIUTA;A=\"b:c\":valore\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
        let all = Component::parse(text);
        assert_eq!(all.len(), 1);
        let event = &all[0].children[0];
        assert_eq!(event.text("SUMMARY").unwrap(), "Riunione, prima\nparte");
        let guest = event.get("ATTENDEE").unwrap();
        assert_eq!(guest.param("CN"), Some("Rossi; Anna"));
        assert_eq!(guest.value, "mailto:anna@x.it");
        assert_eq!(all[0].to_string(), text);
    }

    #[test]
    fn long_lines_are_folded_between_characters() {
        let mut c = Component::new("VCARD");
        let long = "perché così è più lungo ".repeat(12);
        c.set_text("NOTE", &long);
        let text = c.to_string();
        assert!(text.split("\r\n").all(|l| l.len() <= 75));
        assert_eq!(Component::parse(&text)[0].text("NOTE").unwrap(), long);
        // Folded with a bare newline and a tab, as some programs do.
        let odd = "BEGIN:VCARD\nNOTE:uno\n\t due\nEND:VCARD";
        assert_eq!(Component::parse(odd)[0].text("NOTE").unwrap(), "uno due");
    }

    #[test]
    fn a_value_cannot_add_lines_or_parameters() {
        let mut c = Component::new("VEVENT");
        c.set_text("SUMMARY", "a\r\nATTACH:http://x");
        c.set(
            "ATTENDEE",
            [Property::new("ATTENDEE", "mailto:a@b.it\r\nX:1").with("CN", "a\";X=1\n")],
        );
        let again = &Component::parse(&c.to_string())[0];
        assert_eq!(again.props.len(), 2);
        assert_eq!(again.get("ATTENDEE").unwrap().param("CN"), Some("a;X=1"));
    }

    #[test]
    fn groups_types_and_structured_values() {
        let c = &Component::parse(
            "BEGIN:VCARD\nitem1.TEL;HOME;TYPE=\"cell,voice\":+39 1\nN:Rossi;Anna\\;Maria;;\nEND:VCARD",
        )[0];
        let tel = c.get("TEL").unwrap();
        assert_eq!(tel.group.as_deref(), Some("item1"));
        assert_eq!(tel.types(), ["home", "cell", "voice"]);
        assert_eq!(
            split_structured(&c.get("N").unwrap().value),
            ["Rossi", "Anna;Maria", "", ""]
        );
        // Never ends, or never starts: nothing breaks.
        assert!(Component::parse("END:VCARD\nBEGIN:VCARD\nFN:x").is_empty());
    }
}
