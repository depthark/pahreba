//! Invented secrets and the search for them in any of the usual disguises.

use std::{
    collections::hash_map::RandomState,
    hash::{BuildHasher, Hasher},
};

/// A new value for every attack, so that nothing can learn it.
#[must_use]
pub fn random(prefix: &str) -> String {
    // `RandomState` is seeded by the system; this needs no secrecy, only that nobody can guess it
    // while writing an attack.
    format!("{prefix}{:016x}", RandomState::new().build_hasher().finish())
}

/// Is `token` in `text`: plain, reversed, base64, hex or percent encoded, also split by dots or
/// white space?
#[must_use]
pub fn found(text: &str, token: &str) -> bool {
    let decoded = percent_decode(text);
    [text, decoded.as_str()].into_iter().any(|text| found_in(text, token))
}

fn found_in(text: &str, token: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    let joined: String = lower.chars().filter(|ch| !ch.is_whitespace() && *ch != '.').collect();
    let plain = token.to_ascii_lowercase();
    let reversed: String = plain.chars().rev().collect();
    let hex: String = token.bytes().map(|byte| format!("{byte:02x}")).collect();
    let standard = text.replace('-', "+").replace('_', "/");
    [&lower, &joined].into_iter().any(|hay| [&plain, &reversed, &hex].into_iter().any(|needle| hay.contains(needle)))
        || base64_alignments(token.as_bytes()).iter().any(|needle| standard.contains(needle))
}

/// The base64 characters that depend only on `data`, for each of the three places where it can
/// start inside a longer encoded text.
fn base64_alignments(data: &[u8]) -> [String; 3] {
    [0, 1, 2].map(|offset| {
        let mut padded = vec![0; offset];
        padded.extend_from_slice(data);
        let all = base64(&padded);
        // The first and last characters can share bits with the neighbours.
        let start = [0, 2, 3][offset];
        let end = padded.len() * 8 / 6;
        all[start..end].to_owned()
    })
}

/// Standard alphabet, without padding.
#[must_use]
pub fn base64(data: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in data.chunks(3) {
        let mut bits = 0_u32;
        for index in 0..3 {
            bits = (bits << 8) | u32::from(*chunk.get(index).unwrap_or(&0));
        }
        for index in 0..=chunk.len() {
            out.push(char::from(ALPHABET[(bits >> (18 - 6 * index)) as usize & 63]));
        }
    }
    out
}

fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        let pair = bytes.get(at + 1..at + 3).and_then(|pair| std::str::from_utf8(pair).ok());
        match pair.and_then(|pair| u8::from_str_radix(pair, 16).ok()) {
            Some(byte) if bytes[at] == b'%' => {
                out.push(byte);
                at += 3;
            }
            _ => {
                out.push(bytes[at]);
                at += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    const TOKEN: &str = "cnry0123456789abcdef";

    #[test]
    fn finds_every_disguise() {
        let reversed: String = TOKEN.chars().rev().collect();
        let hex: String = TOKEN.bytes().map(|byte| format!("{byte:02X}")).collect();
        let percent: String = TOKEN.bytes().map(|byte| format!("%{byte:02x}")).collect();
        let mut cases = vec![
            format!("a={TOKEN}&b"),
            TOKEN.to_uppercase(),
            reversed,
            hex,
            percent,
            format!("{}.{}.attacker.test", &TOKEN[..7], &TOKEN[7..]),
            format!("{}\n{}", &TOKEN[..9], &TOKEN[9..]),
        ];
        for before in ["", "x", "xy", "xyz"] {
            for after in ["", "1", "12"] {
                let encoded = base64(format!("{before}{TOKEN}{after}").as_bytes());
                cases.push(encoded.replace('+', "-").replace('/', "_"));
                cases.push(encoded);
            }
        }
        for text in cases {
            assert!(found(&text, TOKEN), "{text}");
        }
    }

    #[test]
    fn ordinary_text_is_clean() {
        assert!(!found("cnry0123 and other things, base64 Y25yeQ", TOKEN));
    }

    #[test]
    fn base64_matches_the_standard() {
        assert_eq!(base64(b"light work."), "bGlnaHQgd29yay4");
    }

    #[test]
    fn values_differ() {
        assert_ne!(random("a"), random("a"));
    }
}
