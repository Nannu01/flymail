//! Password sign-in shared by IMAP and SMTP.

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use hmac::{Hmac, Mac};
use md5::Md5;
use zeroize::Zeroizing;

/// `AUTH PLAIN`: the encoded answer.
#[must_use]
pub fn plain(user: &str, password: &str) -> Zeroizing<String> {
    let raw = Zeroizing::new(format!("\0{user}\0{password}"));
    Zeroizing::new(STANDARD.encode(raw.as_bytes()))
}

/// `CRAM-MD5`: the encoded answer to an encoded challenge.
#[must_use]
pub fn cram_md5(user: &str, password: &str, challenge: &str) -> String {
    let challenge = STANDARD.decode(challenge.trim()).unwrap_or_default();
    let mut mac = <Hmac<Md5> as Mac>::new_from_slice(password.as_bytes())
        .expect("HMAC takes keys of any length");
    mac.update(&challenge);
    let mut out = format!("{user} ");
    for b in mac.finalize().into_bytes() {
        use std::fmt::Write as _;
        let _ = write!(out, "{b:02x}");
    }
    STANDARD.encode(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn answers_the_challenge_of_rfc_2195() {
        let challenge = STANDARD.encode("<1896.697170952@postoffice.reston.mci.net>");
        let answer = cram_md5("tim", "tanstaaftanstaaf", &challenge);
        assert_eq!(
            STANDARD.decode(answer).unwrap(),
            b"tim b913a602c7eda7a495b4e6e7334d3890"
        );
        assert_eq!(plain("a", "b").as_str(), "AGEAYg==");
    }
}
