//! The colors of accounts and senders outside the page, where CSS does not reach: the same
//! ones of `src/lib/colors.ts` and `globals.css`.

use serde::Serialize;

/// A color for each theme, `#rrggbb`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Tint {
    pub light: String,
    pub dark: String,
}

type Oklch = (f64, f64, f64);

/// `--account-<id>` of globals.css, in the light theme and in the dark one.
const PALETTE: [(&str, Oklch, Oklch); 12] = [
    ("blue", (0.54, 0.23, 262.0), (0.64, 0.194, 258.0)),
    ("indigo", (0.38, 0.16, 280.0), (0.5, 0.24, 280.0)),
    ("violet", (0.6, 0.23, 302.0), (0.72, 0.18, 305.0)),
    ("fuchsia", (0.63, 0.27, 330.0), (0.7, 0.28, 330.0)),
    ("pink", (0.76, 0.15, 356.0), (0.84, 0.098, 356.0)),
    ("red", (0.57, 0.23, 27.0), (0.64, 0.23, 26.0)),
    ("orange", (0.7, 0.19, 48.0), (0.75, 0.17, 55.0)),
    ("amber", (0.79, 0.163, 82.0), (0.88, 0.166, 92.0)),
    ("lime", (0.76, 0.204, 130.0), (0.86, 0.23, 130.0)),
    ("green", (0.55, 0.15, 150.0), (0.66, 0.18, 148.0)),
    ("teal", (0.71, 0.122, 192.0), (0.82, 0.13, 192.0)),
    ("slate", (0.5, 0.03, 250.0), (0.66, 0.03, 250.0)),
];
/// `--account-dl`: how much lighter a custom color is in the dark theme.
const LIGHTER: f64 = 0.08;

/// The color of an account as it is stored: `palette:<id>` or `oklch(L C H)`.
pub fn of_account(stored: &str) -> Tint {
    if let Some((_, light, dark)) = stored
        .strip_prefix("palette:")
        .and_then(|id| PALETTE.iter().find(|(p, ..)| *p == id))
    {
        return tint(*light, *dark);
    }
    let custom: Vec<f64> = stored
        .strip_prefix("oklch(")
        .and_then(|s| s.strip_suffix(')'))
        .map(|s| {
            s.split_whitespace()
                .filter_map(|n| n.parse().ok())
                .collect()
        })
        .unwrap_or_default();
    match custom[..] {
        [l, c, h] => tint((l, c, h), (l + LIGHTER, c, h)),
        _ => tint((0.5, 0.03, 250.0), (0.66, 0.03, 250.0)),
    }
}

/// Text and background of the initials of a sender (`.avatar-initials`).
pub fn of_initials(address: &str) -> (Tint, Tint) {
    let hue = address
        .encode_utf16()
        .fold(0u32, |h, c| h.wrapping_mul(31).wrapping_add(u32::from(c)));
    let h = f64::from(hue % 360);
    (
        tint((0.45, 0.09, h), (0.86, 0.07, h)),
        tint((0.9, 0.04, h), (0.34, 0.05, h)),
    )
}

/// The letters of `SenderAvatar`.
pub fn initials(name: &str) -> String {
    let clean: String = name
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { ' ' })
        .collect();
    let mut parts = clean.split_whitespace();
    let first = parts.next().and_then(|p| p.chars().next());
    let last = parts.next_back().and_then(|p| p.chars().next());
    let letters: String = first.into_iter().chain(last).collect();
    if letters.is_empty() {
        "?".into()
    } else {
        letters.to_uppercase()
    }
}

fn tint(light: Oklch, dark: Oklch) -> Tint {
    Tint {
        light: hex(light),
        dark: hex(dark),
    }
}

/// `OKLCH` to `sRGB` (Björn Ottosson's matrices); what does not fit is cut.
#[allow(clippy::many_single_char_names, reason = "the names of the formula")]
fn hex((l, c, h): Oklch) -> String {
    let (sin, cos) = h.to_radians().sin_cos();
    let (a, b) = (c * cos, c * sin);
    let x = (l + 0.396_337_777_4 * a + 0.215_803_757_3 * b).powi(3);
    let y = (l - 0.105_561_345_8 * a - 0.063_854_172_8 * b).powi(3);
    let z = (l - 0.089_484_177_5 * a - 1.291_485_548 * b).powi(3);
    let channel = |v: f64| {
        let v = if v <= 0.003_130_8 {
            12.92 * v
        } else {
            1.055 * v.powf(1.0 / 2.4) - 0.055
        };
        // Up to 100.0, "{:02x}" needs a whole number.
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let byte = (v.clamp(0.0, 1.0) * 255.0).round() as u8;
        byte
    };
    format!(
        "#{:02x}{:02x}{:02x}",
        channel(4.076_741_662_1 * x - 3.307_711_591_3 * y + 0.230_969_929_2 * z),
        channel(-1.268_438_004_6 * x + 2.609_757_401_1 * y - 0.341_319_396_5 * z),
        channel(-0.004_196_086_3 * x - 0.703_418_614_7 * y + 1.707_614_701 * z),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colors_are_those_of_the_browser() {
        assert_eq!(hex((1.0, 0.0, 0.0)), "#ffffff");
        assert_eq!(hex((0.0, 0.0, 0.0)), "#000000");
        // oklch() of pure sRGB red and blue.
        assert_eq!(hex((0.627_955, 0.257_683, 29.233_9)), "#ff0000");
        assert_eq!(hex((0.452_014, 0.313_214, 264.052)), "#0000ff");
    }

    #[test]
    fn accounts_and_senders() {
        assert_eq!(of_account("palette:red").light, hex((0.57, 0.23, 27.0)));
        assert_eq!(
            of_account("oklch(0.6 0.1 200)").dark,
            hex((0.68, 0.1, 200.0))
        );
        // Something unknown is grey, not a crash.
        assert_eq!(of_account("boh"), of_account("palette:slate"));
        assert_eq!(initials("Mario Rossi"), "MR");
        assert_eq!(initials("\"Anna\" de' Bianchi"), "AB");
        assert_eq!(initials("élite"), "É");
        assert_eq!(initials("…"), "?");
    }
}
