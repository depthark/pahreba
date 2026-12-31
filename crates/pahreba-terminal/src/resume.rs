//! OSC 7577, program resume: a program says how to start it again. The result is only ever a
//! proposal in the session's info. Nothing here runs it.

use std::fmt::Write;

use base64::{Engine, engine::general_purpose::STANDARD_NO_PAD};
use sha2::{Digest, Sha256};

use crate::clean::is_hidden;

pub(crate) const TOKEN_VARIABLE: &str = "OSC7577_TOKEN";
const MAX_SEQUENCE: usize = 4096;
const MAX_ARGUMENTS: usize = 64;
/// How far the clock of a report may be from ours.
const WINDOW_SECONDS: u64 = 60;

/// A new secret for one terminal. `None` where no good source of randomness is at hand: then
/// every report is ignored.
pub(crate) fn token() -> Option<String> {
    #[cfg(unix)]
    {
        use std::io::Read;
        let mut bytes = [0u8; 32];
        std::fs::File::open("/dev/urandom").ok()?.read_exact(&mut bytes).ok()?;
        let alphabet = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789_-";
        Some(bytes.iter().map(|b| char::from(alphabet[usize::from(b & 63)])).collect())
    }
    #[cfg(not(unix))]
    None
}

pub(crate) struct Resume {
    token: Option<String>,
    /// Folder the session would be resumed in.
    folder: String,
    /// The accepted record: owning process and command.
    record: Option<(u64, Vec<String>)>,
    /// Owner and time of the last accepted report, so an older one cannot replace it.
    last: Option<(u64, u64)>,
}

impl Resume {
    pub(crate) fn new(token: Option<String>, folder: String) -> Self {
        Self { token, folder, record: None, last: None }
    }

    pub(crate) fn command(&self) -> Option<Vec<String>> {
        self.record.as_ref().map(|(_, argv)| argv.clone())
    }

    /// Applies the body after `7577;`. `now` is in seconds since 1970.
    pub(crate) fn report(&mut self, body: &str, sequence_length: usize, now: u64) {
        let Some(signed) = self.verified(body) else { return };
        if sequence_length > MAX_SEQUENCE {
            return;
        }
        let pairs: Vec<_> = signed.split(':').map(|pair| pair.split_once('=')).collect();
        let number = |key: &str| {
            let value = pairs.iter().flatten().find(|(k, _)| *k == key)?.1;
            value.parse::<u64>().ok().filter(|_| !value.starts_with('0'))
        };
        let Some(time) = number("time") else { return };
        if time.abs_diff(now) > WINDOW_SECONDS {
            return;
        }
        let Some(owner) = number("pid") else { return };
        if self.last.is_some_and(|(pid, at)| pid == owner && time < at) {
            return;
        }
        match parse(&pairs, &self.folder) {
            Some(Command::Run(argv)) => self.record = Some((owner, argv)),
            Some(Command::Clear) => self.forget(owner),
            // Rejected: the program's command has changed, the old one must not come back.
            None => return self.forget(owner),
        }
        self.last = Some((owner, time));
    }

    fn forget(&mut self, owner: u64) {
        if self.record.as_ref().is_some_and(|(pid, _)| *pid == owner) {
            self.record = None;
        }
    }

    /// The part of the body before `:mac=`, if the mac was made with our token.
    fn verified<'a>(&self, body: &'a str) -> Option<&'a str> {
        let token = self.token.as_ref()?;
        let (signed, mac) = body.rsplit_once(":mac=")?;
        let expected = mac_of(signed, token);
        // Compared without an early exit, so timing says nothing about the right value.
        let differs = expected.len() != mac.len()
            || expected.bytes().zip(mac.bytes()).fold(0, |d, (a, b)| d | (a ^ b.to_ascii_lowercase())) != 0;
        (!differs).then_some(signed)
    }
}

pub(crate) fn mac_of(signed: &str, token: &str) -> String {
    let digest = Sha256::digest(format!("{signed}:{token}").as_bytes());
    digest.iter().fold(String::new(), |mut hex, byte| {
        // Writing into a String cannot fail.
        let _ = write!(hex, "{byte:02x}");
        hex
    })
}

enum Command {
    Run(Vec<String>),
    Clear,
}

/// Strict: anything unexpected rejects the report.
fn parse(pairs: &[Option<(&str, &str)>], folder: &str) -> Option<Command> {
    let mut seen: Vec<&str> = Vec::new();
    let (mut argv, mut clear) = (None, false);
    for pair in pairs {
        let (key, value) = (*pair)?;
        let key_ok = !key.is_empty() && key.bytes().all(|b| b.is_ascii_lowercase());
        let value_ok = value.bytes().all(|b| b.is_ascii_alphanumeric() || b"_.,+/=-".contains(&b));
        if !key_ok || !value_ok || seen.contains(&key) {
            return None;
        }
        seen.push(key);
        match key {
            "argv" => argv = Some(arguments(value)?),
            "clear" => clear = (value == "1").then_some(true)?,
            "cwd" => (decode(value)? == folder).then_some(())?,
            "need" => {
                value.split(',').all(|k| ["pid", "time", "argv", "cwd", "clear", "need"].contains(&k)).then_some(())?
            }
            _ => {}
        }
    }
    match (argv, clear) {
        (Some(argv), false) => Some(Command::Run(argv)),
        (None, true) => Some(Command::Clear),
        _ => None,
    }
}

fn arguments(value: &str) -> Option<Vec<String>> {
    let argv: Vec<String> = value.split(',').map(decode).collect::<Option<_>>()?;
    let program = argv.first()?;
    let bare = !program.contains(['/', '\\', ':']) && !program.starts_with('-');
    let valid = !program.is_empty() && (bare || std::path::Path::new(program).is_absolute());
    (argv.len() <= MAX_ARGUMENTS && valid).then_some(argv)
}

/// Text without controls. Invisible reordering is refused too: the person is asked about this
/// command, so it has to read as what it is.
fn decode(value: &str) -> Option<String> {
    let text = String::from_utf8(STANDARD_NO_PAD.decode(value.trim_end_matches('=')).ok()?).ok()?;
    (!text.chars().any(is_hidden)).then_some(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    const TOKEN: &str = "dummy-token-replace-me";

    fn signed(body: &str) -> String {
        format!("{body}:mac={}", mac_of(body, TOKEN))
    }

    fn encoded(argv: &[&str]) -> String {
        argv.iter().map(|a| STANDARD_NO_PAD.encode(a)).collect::<Vec<_>>().join(",")
    }

    fn resume() -> Resume {
        Resume::new(Some(TOKEN.into()), "/w".into())
    }

    fn report(resume: &mut Resume, body: &str) {
        resume.report(body, body.len() + 9, 1000);
    }

    #[test]
    fn a_signed_report_is_stored_as_a_proposal() {
        let mut resume = resume();
        report(&mut resume, &signed(&format!("pid=7:time=1000:argv={}", encoded(&["nvim", "-S", "a b"]))));
        assert_eq!(resume.command(), Some(vec!["nvim".into(), "-S".into(), "a b".into()]));
        report(&mut resume, &signed("pid=7:time=1001:clear=1"));
        assert_eq!(resume.command(), None);
    }

    #[test]
    fn printed_text_without_the_token_does_nothing() {
        let mut resume = resume();
        let body = format!("pid=7:time=1000:argv={}", encoded(&["sh"]));
        report(&mut resume, &format!("{body}:mac={}", mac_of(&body, "another-token-another-token")));
        report(&mut resume, &body);
        assert_eq!(resume.command(), None);
        let mut none = Resume::new(None, "/w".into());
        report(&mut none, &signed(&body));
        assert_eq!(none.command(), None);
    }

    #[test]
    fn bad_reports_are_refused() {
        let old = format!("pid=7:time=900:argv={}", encoded(&["sh"]));
        let mut fresh = resume();
        report(&mut fresh, &signed(&old));
        assert_eq!(fresh.command(), None, "outside the time window");
        for argv in [&["-rf"][..], &["./x"], &["a\nb"], &["ls", "\u{202e}txt"], &[""]] {
            report(&mut fresh, &signed(&format!("pid=7:time=1000:argv={}", encoded(&["vim"]))));
            report(&mut fresh, &signed(&format!("pid=7:time=1000:argv={}", encoded(argv))));
            assert_eq!(fresh.command(), None, "{argv:?}");
        }
        let elsewhere = format!("pid=7:time=1000:argv={}:cwd={}", encoded(&["vim"]), encoded(&["/other"]));
        report(&mut fresh, &signed(&elsewhere));
        assert_eq!(fresh.command(), None);
        let here = format!("pid=7:time=1000:argv={}:cwd={}", encoded(&["vim"]), encoded(&["/w"]));
        report(&mut fresh, &signed(&here));
        assert!(fresh.command().is_some());
    }

    #[test]
    fn the_hash_matches_a_common_tool() {
        // `printf 'pid=74877:time=1795543200:clear=1:dummy-token-replace-me' | shasum -a 256`
        let mac = mac_of("pid=74877:time=1795543200:clear=1", TOKEN);
        assert_eq!(mac, "c30603369f98fef581a4098be889175b0c74f0641e49f8b25f4326cb38f97c93");
    }
}
