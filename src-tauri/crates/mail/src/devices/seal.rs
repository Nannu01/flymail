//! What protects the data shared between the user's devices: a random secret that never goes
//! to the mailbox, and that the user carries from a device to the other as a code.

use std::fmt;

use hmac::{Hmac, Mac};
use ring::aead::{Aad, CHACHA20_POLY1305, LessSafeKey, NONCE_LEN, Nonce, UnboundKey};
use ring::hkdf::{HKDF_SHA256, KeyType, Salt};
use sha2::{Digest, Sha256};
use zeroize::Zeroizing;

const SECRET: usize = 16;
/// Without the letters that look like numbers.
const ALPHABET: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
/// 26 characters of secret and 2 to notice a wrong one.
const LENGTH: usize = 28;

/// The key of the folder. `epoch` says when it was made: the latest one is the good one.
#[derive(Clone)]
pub struct Key {
    secret: Zeroizing<[u8; SECRET]>,
    epoch: i64,
}

impl fmt::Debug for Key {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Key").finish_non_exhaustive()
    }
}

struct Len(usize);

impl KeyType for Len {
    fn len(&self) -> usize {
        self.0
    }
}

impl Key {
    /// A new one, made at `epoch`.
    #[must_use]
    pub fn random(epoch: i64) -> Self {
        let mut secret = Zeroizing::new([0; SECRET]);
        getrandom::fill(secret.as_mut()).expect("the OS random number generator is available");
        Self { secret, epoch }
    }

    #[must_use]
    pub fn epoch(&self) -> i64 {
        self.epoch
    }

    #[must_use]
    pub fn with_epoch(mut self, epoch: i64) -> Self {
        self.epoch = epoch;
        self
    }

    /// For the keychain.
    #[must_use]
    pub fn to_bytes(&self) -> Zeroizing<Vec<u8>> {
        let mut out = Zeroizing::new(self.secret.to_vec());
        out.extend_from_slice(&self.epoch.to_be_bytes());
        out
    }

    #[must_use]
    pub fn from_bytes(bytes: &[u8]) -> Option<Self> {
        let (secret, epoch) = bytes.split_at_checked(SECRET)?;
        Some(Self {
            secret: Zeroizing::new(secret.try_into().ok()?),
            epoch: i64::from_be_bytes(epoch.try_into().ok()?),
        })
    }

    /// `ABCD-EFGH-…`, to write on another device.
    #[must_use]
    pub fn code(&self) -> Zeroizing<String> {
        let mut plain = Zeroizing::new(String::with_capacity(LENGTH));
        let bits = u128::from_be_bytes(*self.secret);
        for i in (0..26).rev() {
            plain.push(letter((bits >> (5 * i)) & 31));
        }
        let check = check(&plain);
        plain.push_str(&check);
        let mut out = Zeroizing::new(String::with_capacity(LENGTH + 6));
        for (i, c) in plain.chars().enumerate() {
            if i > 0 && i % 4 == 0 {
                out.push('-');
            }
            out.push(c);
        }
        out
    }

    /// Reads a code however it is written. `None` if a character is wrong or missing.
    #[must_use]
    pub fn from_code(code: &str) -> Option<Self> {
        let plain: Zeroizing<String> = Zeroizing::new(
            code.chars()
                .filter(|c| c.is_alphanumeric())
                .map(|c| match c.to_ascii_uppercase() {
                    'O' => '0',
                    'I' | 'L' => '1',
                    c => c,
                })
                .collect(),
        );
        if plain.len() != LENGTH || !plain.is_ascii() || check(&plain[..26]) != plain[26..] {
            return None;
        }
        let mut bits: u128 = 0;
        for (i, c) in plain[..26].bytes().enumerate() {
            let value = ALPHABET.iter().position(|a| *a == c)? as u128;
            // 26 characters hold two bits too many.
            if i == 0 && value > 7 {
                return None;
            }
            bits = (bits << 5) | value;
        }
        Some(Self {
            secret: Zeroizing::new(bits.to_be_bytes()),
            epoch: 0,
        })
    }

    fn derive(&self, purpose: &[u8]) -> Zeroizing<[u8; 32]> {
        let mut out = Zeroizing::new([0; 32]);
        Salt::new(HKDF_SHA256, b"flymail devices 1")
            .extract(self.secret.as_ref())
            .expand(&[purpose], Len(32))
            .and_then(|okm| okm.fill(out.as_mut()))
            .expect("32 bytes are within the limits of HKDF");
        out
    }

    /// A name that says nothing about `what` to who does not have the key.
    #[must_use]
    pub fn tag(&self, what: &str, bytes: usize) -> String {
        use std::fmt::Write as _;
        let mut mac = Hmac::<Sha256>::new_from_slice(self.derive(b"names").as_ref())
            .expect("HMAC takes keys of any length");
        mac.update(what.as_bytes());
        mac.finalize().into_bytes()[..bytes]
            .iter()
            .fold(String::new(), |mut out, b| {
                let _ = write!(out, "{b:02x}");
                out
            })
    }

    fn cipher(&self) -> LessSafeKey {
        let key = UnboundKey::new(&CHACHA20_POLY1305, self.derive(b"seal").as_ref())
            .expect("the key has the right length");
        LessSafeKey::new(key)
    }

    /// Encrypts `data`, which will open only under the same `name`.
    #[must_use]
    pub fn seal(&self, name: &str, data: &[u8]) -> Vec<u8> {
        let mut nonce = [0; NONCE_LEN];
        getrandom::fill(&mut nonce).expect("the OS random number generator is available");
        let mut out = data.to_vec();
        self.cipher()
            .seal_in_place_append_tag(
                Nonce::assume_unique_for_key(nonce),
                Aad::from(name.as_bytes()),
                &mut out,
            )
            .expect("the data is within the limits of the cipher");
        out.splice(0..0, nonce);
        out
    }

    /// `None` if someone else wrote it, or changed it.
    #[must_use]
    pub fn open(&self, name: &str, sealed: &[u8]) -> Option<Vec<u8>> {
        let (nonce, body) = sealed.split_at_checked(NONCE_LEN)?;
        let mut body = body.to_vec();
        let len = self
            .cipher()
            .open_in_place(
                Nonce::try_assume_unique_for_key(nonce).ok()?,
                Aad::from(name.as_bytes()),
                &mut body,
            )
            .ok()?
            .len();
        body.truncate(len);
        Some(body)
    }
}

fn letter(value: u128) -> char {
    char::from(ALPHABET[usize::try_from(value & 31).unwrap_or(0)])
}

fn check(plain: &str) -> String {
    let hash = Sha256::digest(plain.as_bytes());
    [hash[0], hash[1]]
        .iter()
        .map(|b| letter(u128::from(*b)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_code_brings_the_same_key() {
        for _ in 0..50 {
            let key = Key::random(7);
            let code = key.code();
            assert_eq!(code.len(), 34);
            let written = code.to_lowercase().replace('-', " ").replace('0', "o");
            let back = Key::from_code(&written).unwrap();
            assert_eq!(back.secret, key.secret);
            assert_eq!(back.tag("x", 4), key.tag("x", 4));
            let kept = Key::from_bytes(&key.to_bytes()).unwrap();
            assert_eq!((kept.epoch(), &kept.secret), (7, &key.secret));
        }
    }

    #[test]
    fn a_typing_error_is_noticed() {
        let code = Key::random(0).code().replace('-', "");
        assert!(Key::from_code(&code[1..]).is_none());
        let mut missed = 0;
        for i in 0..LENGTH {
            let mut other = code.clone().into_bytes();
            other[i] = if other[i] == b'7' { b'5' } else { b'7' };
            missed += u32::from(Key::from_code(std::str::from_utf8(&other).unwrap()).is_some());
        }
        assert!(missed <= 1, "{missed} errors not noticed");
        assert!(Key::from_code("").is_none());
        assert!(Key::from_code("è".repeat(28).as_str()).is_none());
    }

    #[test]
    fn only_the_same_key_and_name_open() {
        let key = Key::random(0);
        let sealed = key.seal("state.a", b"dati");
        assert_eq!(key.open("state.a", &sealed).as_deref(), Some(&b"dati"[..]));
        assert_ne!(sealed, key.seal("state.a", b"dati"));
        assert!(key.open("state.b", &sealed).is_none());
        assert!(Key::random(0).open("state.a", &sealed).is_none());
        let mut changed = sealed.clone();
        changed[14] ^= 1;
        assert!(key.open("state.a", &changed).is_none());
        assert!(key.open("state.a", b"x").is_none());
    }
}
