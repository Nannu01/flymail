//! Tokens of the agents (`docs/SECURITY.md` §5.1).

use sha2::{Digest, Sha256};

const PREFIX: &str = "fly_";
const DIGITS: &[u8; 62] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";
/// Digits in base 62 of a number of 256 bits.
const LENGTH: usize = 43;

/// A token just made: `text` is shown to the user once, only `hash` is kept.
pub struct NewToken {
    pub text: String,
    pub hash: String,
    /// The start, to recognize it in a list.
    pub prefix: String,
}

impl std::fmt::Debug for NewToken {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "NewToken({}…)", self.prefix)
    }
}

impl NewToken {
    #[must_use]
    pub fn random() -> Self {
        let mut bytes = [0u8; 32];
        getrandom::fill(&mut bytes).expect("the OS random number generator is available");
        let text = format!("{PREFIX}{}", base62(bytes));
        Self {
            hash: hash_token(&text),
            prefix: text.chars().take(8).collect(),
            text,
        }
    }
}

fn base62(mut number: [u8; 32]) -> String {
    let mut digits = [b'0'; LENGTH];
    for digit in digits.iter_mut().rev() {
        let mut rest = 0u32;
        for byte in &mut number {
            let n = rest * 256 + u32::from(*byte);
            *byte = u8::try_from(n / 62).unwrap_or(0);
            rest = n % 62;
        }
        *digit = DIGITS[rest as usize];
    }
    digits.iter().map(|&d| char::from(d)).collect()
}

/// SHA-256 in hexadecimal. A token has 256 random bits: it needs no slow hash, and looking for
/// its hash in the database tells nothing to who measures the time.
#[must_use]
pub fn hash_token(token: &str) -> String {
    Sha256::digest(token.as_bytes())
        .iter()
        .fold(String::with_capacity(64), |mut out, b| {
            use std::fmt::Write as _;
            let _ = write!(out, "{b:02x}");
            out
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens_are_long_and_different() {
        let (a, b) = (NewToken::random(), NewToken::random());
        assert_ne!(a.text, b.text);
        assert_eq!(a.text.len(), 47);
        assert!(a.text.starts_with("fly_") && a.text.starts_with(&a.prefix));
        assert_eq!(a.hash, hash_token(&a.text));
        assert!(
            !format!("{a:?}").contains(&a.text),
            "never whole in the logs"
        );
        assert_eq!(base62([0; 32]), "0".repeat(43));
        let mut one = [0; 32];
        one[31] = 63;
        assert!(base62(one).ends_with("011"));
    }
}
