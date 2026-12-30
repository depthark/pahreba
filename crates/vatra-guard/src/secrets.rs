//! CONTRACT: signatures only. Built in wave 2.
//!
//! Every pass walks the text once and no byte is looked at more than a fixed number of times, so
//! hostile input cannot slow the scan down. All ranges start and end next to ASCII bytes or at an
//! end of the text, so they are character boundaries.

use std::{collections::HashSet, ops::Range};

use url::Url;

use crate::paths::is_invisible;

type Found = Vec<Range<usize>>;

/// Places in `text` that look like credentials. The core cuts them out before anything is stored or
/// shown to a model. A second line of defence: patterns miss things.
#[must_use]
pub fn scan_secrets(text: &str) -> Vec<Range<usize>> {
    let mut found = Vec::new();
    private_keys(text, &mut found);
    words(text.as_bytes(), &mut found);
    url_passwords(text, &mut found);
    webhooks(text, &mut found);
    merge(found)
}

/// Web addresses in a text typed by the user, in the form `Url::as_str` gives.
#[must_use]
pub fn user_urls(text: &str) -> Vec<String> {
    let bytes = text.as_bytes();
    let (mut urls, mut seen, mut done) = (Vec::new(), HashSet::new(), 0);
    for (separator, _) in text.match_indices("://") {
        let start = separator - bytes[done.min(separator)..separator].iter().rev().take_while(|b| is_word(**b)).count();
        let scheme = &text[start..separator];
        if separator < done || !(scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https")) {
            continue;
        }
        let rest = &text[separator + 3..];
        done = separator + 3 + rest.find(ends_url).unwrap_or(rest.len());
        if let Some(url) = accept_url(trim_url(&text[start..done]))
            && seen.insert(url.clone())
        {
            urls.push(url);
        }
    }
    urls
}

fn ends_url(c: char) -> bool {
    c.is_whitespace() || "<>\"'`|“”‘’„«»‹›。，、；：！？（）【】「」".contains(c)
}

/// Removes punctuation of the sentence around the address, and brackets that were never opened.
fn trim_url(mut url: &str) -> &str {
    let count = |c| url.bytes().filter(|byte| *byte == c).count();
    let (mut round, mut square) = (count(b')').saturating_sub(count(b'(')), count(b']').saturating_sub(count(b'[')));
    while let Some(last) = url.chars().next_back() {
        match last {
            '.' | ',' | ';' | ':' | '!' | '?' | '*' => {}
            ')' if round > 0 => round -= 1,
            ']' if square > 0 => square -= 1,
            _ => break,
        }
        url = &url[..url.len() - 1];
    }
    url
}

fn accept_url(typed: &str) -> Option<String> {
    // A backslash is read as `/` by the parser and as something else by people. Invisible
    // characters change the address without changing what the user saw.
    if typed.chars().any(|c| c == '\\' || c.is_control() || is_invisible(c)) {
        return None;
    }
    let authority = typed.split_once("://")?.1.split(['/', '?', '#']).next()?;
    // No user name, no host in another alphabet, plain or percent encoded.
    if authority.is_empty() || !authority.is_ascii() || authority.contains(['@', '%']) {
        return None;
    }
    let url = Url::parse(typed).ok()?;
    url.host_str().is_some_and(|host| !host.is_empty()).then(|| url.as_str().to_owned())
}

fn merge(mut found: Found) -> Found {
    found.sort_by_key(|range| (range.start, range.end));
    let mut merged: Found = Vec::with_capacity(found.len());
    for range in found {
        match merged.last_mut() {
            Some(last) if range.start <= last.end => last.end = last.end.max(range.end),
            _ => merged.push(range),
        }
    }
    merged
}

/// PEM and PGP blocks. A block without its end marker counts up to the end of the text.
fn private_keys(text: &str, found: &mut Found) {
    let bytes = text.as_bytes();
    let begins: Vec<usize> = text.match_indices("-----BEGIN ").map(|(at, _)| at).collect();
    let ends: Vec<usize> = text.match_indices("-----END ").map(|(at, _)| at).collect();
    let (mut next_end, mut done) = (0, 0);
    for (index, &begin) in begins.iter().enumerate() {
        let header = &bytes[begin + 11..bytes.len().min(begin + 60)];
        if begin < done || !contains(header, b"PRIVATE KEY") {
            continue;
        }
        while ends.get(next_end).is_some_and(|end| *end < begin) {
            next_end += 1;
        }
        let end = ends.get(next_end).copied().unwrap_or(bytes.len());
        let next_begin = begins.get(index + 1).copied().unwrap_or(bytes.len());
        // Program code names the markers without a key between them.
        if !has_key_material(&bytes[begin..end.min(next_begin)]) {
            continue;
        }
        let after = bytes.len().min(end + 9);
        let tail = &bytes[after..bytes.len().min(after + 64)];
        done = tail.windows(5).position(|w| w == b"-----").map_or(after, |at| after + at + 5);
        found.push(begin..done);
    }
}

fn has_key_material(body: &[u8]) -> bool {
    body.split(|b| !(b.is_ascii_alphanumeric() || *b == b'+' || *b == b'/'))
        .any(|run| run.len() >= 32 && run.iter().any(u8::is_ascii_digit))
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    haystack.windows(needle.len()).any(|window| window == needle)
}

/// Letters, digits, `_` and `-`: what tokens and names of settings are made of.
fn is_word(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-'
}

fn run_end(bytes: &[u8], from: usize, part: impl Fn(u8) -> bool) -> usize {
    bytes.len().min(from + bytes[from.min(bytes.len())..].iter().take_while(|b| part(**b)).count())
}

/// One pass over all words: known token shapes, `Bearer` headers and `name=value` settings.
fn words(bytes: &[u8], found: &mut Found) {
    let mut values = Values::default();
    let mut at = 0;
    while at < bytes.len() {
        if !is_word(bytes[at]) {
            at += 1;
            continue;
        }
        let mut start = at;
        at = run_end(bytes, at, is_word);
        // In a JSON string the `n` of `\n` sticks to the token after it.
        if start > 0 && bytes[start - 1] == b'\\' && matches!(bytes[start], b'n' | b't' | b'r') && at - start > 1 {
            start += 1;
        }
        let word = &bytes[start..at];
        found.extend(token(bytes, start, at));
        if word.eq_ignore_ascii_case(b"bearer") {
            found.extend(header_value(bytes, start, at, false));
        } else if word.eq_ignore_ascii_case(b"basic") {
            found.extend(header_value(bytes, start, at, true));
        } else if let Some(name) = secret_name(word) {
            found.extend(values.assigned(bytes, start, at, name));
        }
    }
}

#[derive(Clone, Copy)]
enum Rest {
    Alnum,
    Word,
    UpperDigits,
}

/// Prefix, smallest and largest length of what follows, and its alphabet.
const TOKENS: &[(&str, usize, usize, Rest)] = &[
    ("AKIA", 16, 16, Rest::UpperDigits),
    ("ASIA", 16, 16, Rest::UpperDigits),
    ("ghp_", 36, 255, Rest::Alnum),
    ("gho_", 36, 255, Rest::Alnum),
    ("ghu_", 36, 255, Rest::Alnum),
    ("ghs_", 36, 255, Rest::Alnum),
    ("ghr_", 36, 255, Rest::Alnum),
    ("github_pat_", 36, 255, Rest::Word),
    ("glpat-", 20, 255, Rest::Word),
    ("gloas-", 20, 255, Rest::Word),
    ("glrt-", 20, 255, Rest::Word),
    ("gldt-", 20, 255, Rest::Word),
    ("xoxa-", 10, 255, Rest::Word),
    ("xoxb-", 10, 255, Rest::Word),
    ("xoxe-", 10, 255, Rest::Word),
    ("xoxp-", 10, 255, Rest::Word),
    ("xoxr-", 10, 255, Rest::Word),
    ("xoxs-", 10, 255, Rest::Word),
    ("xapp-", 20, 255, Rest::Word),
    ("AIza", 35, 35, Rest::Word),
    ("GOCSPX-", 24, 255, Rest::Word),
    ("sk_live_", 16, 255, Rest::Alnum),
    ("sk_test_", 16, 255, Rest::Alnum),
    ("rk_live_", 16, 255, Rest::Alnum),
    ("rk_test_", 16, 255, Rest::Alnum),
    ("whsec_", 24, 255, Rest::Alnum),
    ("sk-ant-", 20, 512, Rest::Word),
    ("sk-proj-", 20, 512, Rest::Word),
    ("sk-svcacct-", 20, 512, Rest::Word),
    ("sk-admin-", 20, 512, Rest::Word),
    // Older OpenAI keys and those of services that copied the shape.
    ("sk-", 32, 255, Rest::Alnum),
    ("npm_", 36, 36, Rest::Alnum),
    ("pypi-", 50, 512, Rest::Word),
    ("hf_", 34, 34, Rest::Alnum),
];

/// A token that is recognised by its own shape, in the word `start..end`.
fn token(bytes: &[u8], start: usize, end: usize) -> Option<Range<usize>> {
    let word = &bytes[start..end];
    let dotted = |from: usize, least: usize| {
        let to = run_end(bytes, from + 1, is_word);
        (bytes.get(from) == Some(&b'.') && to - (from + 1) >= least).then_some(to)
    };
    if word.starts_with(b"eyJ") && word.len() >= 10 {
        let claims = dotted(end, 4).filter(|_| bytes.get(end + 1..end + 4) == Some(b"eyJ"))?;
        return dotted(claims, 10).map(|signature| start..signature);
    }
    if word == b"ya29" {
        return dotted(end, 30).map(|to| start..to);
    }
    let shaped = TOKENS.iter().any(|&(prefix, least, most, alphabet)| {
        word.strip_prefix(prefix.as_bytes()).is_some_and(|rest| {
            let fits = rest.iter().all(|&b| match alphabet {
                Rest::Alnum => b.is_ascii_alphanumeric(),
                Rest::Word => true,
                Rest::UpperDigits => b.is_ascii_uppercase() || b.is_ascii_digit(),
            });
            // Real keys hold digits or both cases; names of functions and settings do not.
            let random = matches!(alphabet, Rest::UpperDigits)
                || rest.iter().any(u8::is_ascii_digit)
                || (rest.iter().any(u8::is_ascii_uppercase) && rest.iter().any(u8::is_ascii_lowercase));
            (least..=most).contains(&rest.len()) && fits && random && !is_placeholder(rest)
        })
    });
    shaped.then_some(start..end)
}

fn is_placeholder(value: &[u8]) -> bool {
    const MARKS: &[&str] = &[
        "example",
        "changeme",
        "change_me",
        "change-me",
        "replace",
        "your_",
        "your-",
        "yourt",
        "dummy",
        "placeholder",
        "redacted",
        "sample",
        "xxxx",
        "****",
        "....",
    ];
    let lower = value.iter().take(128).map(u8::to_ascii_lowercase).collect::<Vec<_>>();
    MARKS.iter().any(|mark| contains(&lower, mark.as_bytes()))
}

/// The value after `Bearer` or `Basic`. `Basic` counts only in an authorization header, the word is
/// too common otherwise.
fn header_value(bytes: &[u8], start: usize, end: usize, basic: bool) -> Option<Range<usize>> {
    let announced = contains(&bytes[start.saturating_sub(32)..start].to_ascii_lowercase(), b"authorization");
    let from = run_end(bytes, end, |b| b == b' ' || b == b'\t');
    if from == end || (basic && !announced) {
        return None;
    }
    let to = run_end(bytes, from, |b| b.is_ascii_alphanumeric() || b"._~+/=-".contains(&b));
    let value = &bytes[from..to];
    let enough = if announced { 8 } else { 20 };
    // Words such as `test-key` are not keys: real ones hold digits or capitals.
    let mixed = value.iter().any(|b| b.is_ascii_digit() || b.is_ascii_uppercase());
    let secret = value.len() >= enough && mixed && !is_placeholder(value) && (announced || looks_random(value));
    secret.then_some(from..to)
}

#[derive(Clone, Copy, PartialEq)]
enum Name {
    /// People choose passwords, so they look less random than keys made by machines.
    Password,
    Key,
}

fn secret_name(word: &[u8]) -> Option<Name> {
    // .NET writes the public name of a library signer as `PublicKeyToken=31bf...`.
    if word.eq_ignore_ascii_case(b"publickeytoken") {
        return None;
    }
    let ends = |suffix: &&str| {
        word.len() >= suffix.len() && word[word.len() - suffix.len()..].eq_ignore_ascii_case(suffix.as_bytes())
    };
    if ["password", "passwd", "pwd", "passphrase"].iter().any(ends) {
        return Some(Name::Password);
    }
    [
        "secret",
        "token",
        "secret_key",
        "secretkey",
        "api_key",
        "apikey",
        "api-key",
        "access_key",
        "accesskey",
        "private_key",
        "privatekey",
        "secret_key_base",
        "accountkey",
    ]
    .iter()
    .any(ends)
    .then_some(Name::Key)
}

/// Finds values of settings. Remembers where the last run of value bytes ended, so that
/// `token=token=token=...` is walked once and not once per name.
#[derive(Default)]
struct Values {
    /// Per kind of value: bare, after `"`, `'` or `` ` ``, and in the style of `.env` files.
    ends: [usize; 5],
}

impl Values {
    fn assigned(&mut self, bytes: &[u8], start: usize, end: usize, name: Name) -> Option<Range<usize>> {
        let skip = |from, set: &[u8]| from + bytes[from..].iter().take(8).take_while(|b| set.contains(b)).count();
        // `"token": ...`, also with escaped quotes inside a JSON string.
        let mut at = skip(end, b"\\\"'`");
        let spaced = skip(at, b" \t");
        let operator = skip(spaced, b"=:>");
        // `token::open` is a path in code, not a setting.
        at = if operator > spaced && &bytes[spaced..operator] != b"::" {
            skip(operator, b" \t")
        } else if spaced > at && bytes[start..end].starts_with(b"--") {
            spaced
        } else {
            return None;
        };
        at = skip(at, b"\\");
        let quote = bytes.get(at).and_then(|b| b"\"'`".iter().position(|q| q == b));
        // `NAME=value` with a name in capitals: brackets and `&` belong to the value.
        let env = bytes.get(end) == Some(&b'=') && !bytes[start..end].iter().any(u8::is_ascii_lowercase);
        let kind = quote.map_or(if env { 4 } else { 0 }, |index| index + 1);
        let from = at + usize::from(quote.is_some());
        let stops: &[u8] = [b"\"'`,;&<>()[]{}" as &[u8], b"\"", b"'", b"`", b"\"'`"][kind];
        let part = |b: u8| !(b.is_ascii_whitespace() || stops.contains(&b));
        // A run that was already judged is not judged again.
        if from < self.ends[kind] {
            return None;
        }
        let to = run_end(bytes, from, part);
        self.ends[kind] = to;
        // A quoted text that goes on after a space is a sentence, not a key.
        if quote.is_some() && bytes.get(to).is_some_and(|b| *b == b' ') {
            return None;
        }
        // A closing quote of a JSON string is written as `\"`.
        let to = to - usize::from(to > from && bytes[to - 1] == b'\\');
        is_secret_value(&bytes[from..to], name, quote.is_some()).then_some(from..to)
    }
}

/// Entropy and shape are judged on the start of a long value, the range covers all of it.
fn is_secret_value(value: &[u8], name: Name, quoted: bool) -> bool {
    let sample = &value[..value.len().min(128)];
    let starts = |prefix: &&str| sample.starts_with(prefix.as_bytes());
    let has = |mark: &str| contains(sample, mark.as_bytes());
    let digit = sample.iter().any(u8::is_ascii_digit);
    let letter = sample.iter().any(u8::is_ascii_alphabetic);
    let symbol = sample.iter().any(|b| !(b.is_ascii_alphanumeric() || b"_.-:/".contains(b)));
    // `process.env.API_KEY!` and `options.key?.trim` are code.
    let dotted = has(".") && sample.iter().all(|b| b.is_ascii_alphanumeric() || b"_.!?".contains(b));
    if value.len() < 8
        || !letter
        || !(digit || symbol)
        || ["$", "<", "{", "%", "/", "./", "../", "~/", "^", "!", "http"].iter().any(starts)
        || (dotted && !looks_random(sample))
        || ["://", "::", "?.", "()", "${", "{{", "\\"].iter().any(|mark| has(mark))
        // A path.
        || (has("/") && has("."))
        || is_placeholder(sample)
        || is_uuid(value)
    {
        return false;
    }
    let chosen_by_a_person = name == Name::Password && quoted && digit;
    (symbol || chosen_by_a_person || looks_random(sample)) && entropy(sample) >= 2.8
}

/// Names in code (`parse_token2`, `response.access_token`) rarely switch between letters and digits
/// more than twice; random values do all the time.
fn looks_random(value: &[u8]) -> bool {
    let sample = &value[..value.len().min(128)];
    let switches = sample
        .windows(2)
        .filter(|pair| {
            (pair[0].is_ascii_digit() && pair[1].is_ascii_alphabetic())
                || (pair[0].is_ascii_alphabetic() && pair[1].is_ascii_digit())
        })
        .count();
    switches >= 3
}

fn is_uuid(value: &[u8]) -> bool {
    value.len() == 36
        && value.iter().enumerate().all(|(at, b)| match at {
            8 | 13 | 18 | 23 => *b == b'-',
            _ => b.is_ascii_hexdigit(),
        })
}

/// Shannon entropy in bits per byte.
fn entropy(sample: &[u8]) -> f64 {
    let mut counts = [0_u32; 256];
    for &byte in sample {
        counts[usize::from(byte)] += 1;
    }
    let length = sample.len() as f64;
    counts.iter().filter(|count| **count > 0).map(|&count| f64::from(count) / length).map(|p| -p * p.log2()).sum()
}

/// `scheme://user:password@host`: only the password is cut out.
fn url_passwords(text: &str, found: &mut Found) {
    let bytes = text.as_bytes();
    for (separator, _) in text.match_indices("://") {
        let start = separator + 3;
        let limit = &bytes[..bytes.len().min(start + 512)];
        let end = run_end(limit, start, |b| !(b.is_ascii_whitespace() || b"/?#\"'`<>".contains(&b)));
        let authority = &bytes[start..end];
        let Some(at) = authority.iter().rposition(|b| *b == b'@') else { continue };
        let Some(colon) = authority[..at].iter().position(|b| *b == b':') else { continue };
        let password = &authority[colon + 1..at];
        let lower = password.to_ascii_lowercase();
        // Defaults of local databases and words that stand for "your password here".
        let example = password.len() < 3
            || ["password", "pass", "pwd", "secret", "token", "postgres", "root", "guest"]
                .iter()
                .any(|w| lower == w.as_bytes())
            || password.starts_with(b"$")
            || password.starts_with(b"{")
            || password.starts_with(b"<")
            || password.starts_with(b"%s")
            || password.starts_with(b"*")
            || is_placeholder(password);
        if !example {
            found.push(start + colon + 1..start + at);
        }
    }
}

/// A Slack webhook address is itself the credential.
fn webhooks(text: &str, found: &mut Found) {
    const PREFIX: &str = "hooks.slack.com/services/";
    for (at, _) in text.match_indices(PREFIX) {
        let from = at + PREFIX.len();
        let to = run_end(text.as_bytes(), from, |b| is_word(b) || b == b'/');
        if to - from >= 30 {
            found.push(from..to);
        }
    }
}

#[cfg(test)]
#[path = "secrets_tests.rs"]
mod tests;
