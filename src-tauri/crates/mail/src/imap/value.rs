//! Tolerant parser for IMAP responses: atoms, strings, literals and nested lists.
//!
//! It never fails: real servers send malformed structures, and one odd message must not stop
//! the sync of a whole mailbox.

use base64::Engine as _;
use base64::engine::{DecodePaddingMode, GeneralPurpose, GeneralPurposeConfig};

/// Nesting limit: deeper lists are flattened, so a hostile message cannot exhaust the stack.
const MAX_DEPTH: usize = 64;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Value {
    Nil,
    /// Anything unquoted: keywords, numbers, `\Seen`, `BODY[1.2]<0>`.
    Atom(String),
    /// A quoted string or a literal.
    Str(Vec<u8>),
    List(Vec<Value>),
}

impl Value {
    /// Text of an atom or string (lossy UTF-8).
    #[must_use]
    pub fn text(&self) -> Option<String> {
        match self {
            Self::Atom(a) => Some(a.clone()),
            Self::Str(s) => Some(String::from_utf8_lossy(s).into_owned()),
            Self::Nil | Self::List(_) => None,
        }
    }

    #[must_use]
    pub fn bytes(&self) -> Option<&[u8]> {
        match self {
            Self::Atom(a) => Some(a.as_bytes()),
            Self::Str(s) => Some(s),
            Self::Nil | Self::List(_) => None,
        }
    }

    #[must_use]
    pub fn list(&self) -> Option<&[Value]> {
        match self {
            Self::List(l) => Some(l),
            _ => None,
        }
    }

    #[must_use]
    pub fn number(&self) -> Option<u64> {
        self.text()?.parse().ok()
    }

    /// Case-insensitive comparison with a keyword.
    #[must_use]
    pub fn is(&self, word: &str) -> bool {
        matches!(self, Self::Atom(a) if a.eq_ignore_ascii_case(word))
    }
}

/// Parses one complete response (with its literals inline).
#[must_use]
pub fn parse(raw: &[u8]) -> Vec<Value> {
    let mut parser = Parser { raw, at: 0 };
    let mut out = Vec::new();
    while parser.at < raw.len() {
        out.extend(parser.values(0));
        // A stray `)` at the top level.
        parser.at += 1;
    }
    out
}

struct Parser<'a> {
    raw: &'a [u8],
    at: usize,
}

impl Parser<'_> {
    fn peek(&self) -> Option<u8> {
        self.raw.get(self.at).copied()
    }

    /// Values up to the closing parenthesis (not consumed) or the end.
    fn values(&mut self, depth: usize) -> Vec<Value> {
        let mut out = Vec::new();
        while let Some(c) = self.peek() {
            match c {
                b')' => break,
                b' ' | b'\r' | b'\n' | b'\t' => self.at += 1,
                b'(' => {
                    self.at += 1;
                    if depth < MAX_DEPTH {
                        let inner = self.values(depth + 1);
                        self.at += 1;
                        out.push(Value::List(inner));
                    }
                }
                b'"' => out.push(self.quoted()),
                b'{' => out.push(self.literal()),
                _ => out.push(self.atom()),
            }
        }
        out
    }

    fn quoted(&mut self) -> Value {
        self.at += 1;
        let mut out = Vec::new();
        while let Some(c) = self.peek() {
            self.at += 1;
            match c {
                b'"' => break,
                b'\\' => {
                    if let Some(next) = self.peek() {
                        out.push(next);
                        self.at += 1;
                    }
                }
                _ => out.push(c),
            }
        }
        Value::Str(out)
    }

    fn literal(&mut self) -> Value {
        let rest = &self.raw[self.at..];
        let Some((len, header)) = literal_header(rest) else {
            return self.atom();
        };
        let start = (self.at + header).min(self.raw.len());
        let end = start.saturating_add(len).min(self.raw.len());
        self.at = end;
        Value::Str(self.raw[start..end].to_vec())
    }

    fn atom(&mut self) -> Value {
        let start = self.at;
        let mut brackets = 0usize;
        while let Some(c) = self.peek() {
            match c {
                b'[' => brackets += 1,
                b']' => brackets = brackets.saturating_sub(1),
                b'\r' | b'\n' => break,
                // `BODY[HEADER.FIELDS (SUBJECT)]` is one atom.
                b' ' | b'(' | b')' | b'"' if brackets == 0 => break,
                _ => {}
            }
            self.at += 1;
        }
        if self.at == start {
            self.at += 1;
        }
        let text = String::from_utf8_lossy(&self.raw[start..self.at.min(self.raw.len())]);
        if text.eq_ignore_ascii_case("NIL") {
            Value::Nil
        } else {
            Value::Atom(text.into_owned())
        }
    }
}

/// `{123}\r\n` at the start of `raw`: the length and the size of the header.
fn literal_header(raw: &[u8]) -> Option<(usize, usize)> {
    let close = raw.iter().position(|&c| c == b'}')?;
    let digits = std::str::from_utf8(raw.get(1..close)?).ok()?;
    let len = digits.trim_end_matches('+').parse().ok()?;
    raw[close + 1..]
        .starts_with(b"\r\n")
        .then_some((len, close + 3))
}

/// The length of the literal announced at the end of `line`, if any.
#[must_use]
pub fn trailing_literal(line: &[u8]) -> Option<usize> {
    let open = line.iter().rposition(|&c| c == b'{')?;
    let (len, header) = literal_header(&line[open..])?;
    (open + header == line.len()).then_some(len)
}

const UTF7: GeneralPurpose = GeneralPurpose::new(
    &base64::alphabet::IMAP_MUTF7,
    GeneralPurposeConfig::new()
        .with_encode_padding(false)
        .with_decode_allow_trailing_bits(true)
        .with_decode_padding_mode(DecodePaddingMode::Indifferent),
);

/// The opposite of [`decode_utf7`], to create mailboxes.
#[must_use]
pub fn encode_utf7(name: &str) -> String {
    fn flush(units: &mut Vec<u8>, out: &mut String) {
        if !units.is_empty() {
            out.push('&');
            UTF7.encode_string(&*units, out);
            out.push('-');
            units.clear();
        }
    }
    let mut out = String::new();
    let mut units: Vec<u8> = Vec::new();
    for c in name.chars() {
        if matches!(c, ' '..='~') {
            flush(&mut units, &mut out);
            out.push(c);
            if c == '&' {
                out.push('-');
            }
        } else {
            let mut buf = [0u16; 2];
            for unit in c.encode_utf16(&mut buf) {
                units.extend(unit.to_be_bytes());
            }
        }
    }
    flush(&mut units, &mut out);
    out
}

/// Mailbox and label names are in "modified UTF-7" (RFC 3501 §5.1.3): `Universit&AOA-`.
#[must_use]
pub fn decode_utf7(name: &str) -> String {
    let mut out = String::new();
    let mut rest = name;
    while let Some(start) = rest.find('&') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        let Some(end) = after.find('-') else {
            out.push('&');
            rest = after;
            continue;
        };
        let code = &after[..end];
        if code.is_empty() {
            out.push('&');
        } else if let Ok(bytes) = UTF7.decode(code) {
            let units: Vec<u16> = bytes
                .chunks_exact(2)
                .map(|b| u16::from_be_bytes([b[0], b[1]]))
                .collect();
            out.push_str(&String::from_utf16_lossy(&units));
        } else {
            out.push('&');
            out.push_str(&after[..=end]);
        }
        rest = &after[end + 1..];
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn atom(s: &str) -> Value {
        Value::Atom(s.into())
    }

    #[test]
    fn parses_a_gmail_fetch() {
        let raw = b"* 7 FETCH (X-GM-LABELS (\"\\\\Inbox\" \"Lavoro\") UID 42 \
            BODY[HEADER.FIELDS (SUBJECT)] {9}\r\nab)(\"\r\nc\r BODY[1]<0> NIL)\r\n";
        let v = parse(raw);
        assert_eq!(v[1], atom("7"));
        assert!(v[2].is("fetch"));
        let items = v[3].list().unwrap();
        assert_eq!(items[1].list().unwrap()[0].text().unwrap(), "\\Inbox");
        assert_eq!(items[3].number(), Some(42));
        assert_eq!(items[4], atom("BODY[HEADER.FIELDS (SUBJECT)]"));
        assert_eq!(items[5].bytes().unwrap(), b"ab)(\"\r\nc\r");
        assert_eq!(items[7], Value::Nil);
    }

    #[test]
    fn survives_malformed_input() {
        for raw in [
            &b"* OK it's \"fine"[..],
            b")))((",
            b"{99}\r\nshort",
            b"{x}",
            b"",
            b"\"\\",
        ] {
            let _ = parse(raw);
        }
        let deep = vec![b'('; 100_000];
        let _ = parse(&deep);
    }

    #[test]
    fn finds_the_literal_at_the_end_of_a_line() {
        assert_eq!(trailing_literal(b"* 1 FETCH (BODY[1] {12}\r\n"), Some(12));
        assert_eq!(trailing_literal(b"* 1 FETCH ({12} x)\r\n"), None);
        assert_eq!(trailing_literal(b"* OK\r\n"), None);
    }

    #[test]
    fn decodes_modified_utf7() {
        assert_eq!(decode_utf7("Universit&AOA-"), "Università");
        assert_eq!(decode_utf7("A &- B/&ZeVnLIqe-"), "A & B/日本語");
        assert_eq!(decode_utf7("rotto &zz"), "rotto &zz");
        for name in ["Università", "A & B/日本語", "INBOX", "già 🙂"] {
            assert_eq!(decode_utf7(&encode_utf7(name)), name);
        }
        assert_eq!(encode_utf7("Università"), "Universit&AOA-");
    }
}
