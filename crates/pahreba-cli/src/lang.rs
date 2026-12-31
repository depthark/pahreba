//! Texts in Slovak, Czech and English. Pahreba's own words only; foreign values are made safe by the
//! caller before they are put into a text.

use fluent_bundle::{FluentArgs, FluentResource, FluentValue, concurrent::FluentBundle};
use pahreba_contracts::{DenyReason, Reason};
use pahreba_contracts::{Failure, LimitKind, Notice};
use pahreba_core::{StoreError, TaskState};
use pahreba_guard::Refusal;
use pahreba_models::VaultError;

use crate::safe::safe;

/// How SQLite and the systems name a full disk.
const FULL_DISK: [&str; 3] = ["database or disk is full", "No space left on device", "not enough space on the disk"];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, clap::ValueEnum)]
pub enum Code {
    Sk,
    Cs,
    #[default]
    En,
}

impl Code {
    #[cfg(test)]
    pub const ALL: [Self; 3] = [Self::En, Self::Sk, Self::Cs];

    pub fn source(self) -> &'static str {
        match self {
            Self::En => include_str!("../locales/en.ftl"),
            Self::Sk => include_str!("../locales/sk.ftl"),
            Self::Cs => include_str!("../locales/cs.ftl"),
        }
    }

    /// English for anything unknown.
    pub fn from_tag(tag: &str) -> Self {
        match tag {
            "sk" => Self::Sk,
            "cs" => Self::Cs,
            _ => Self::En,
        }
    }

    pub fn tag(self) -> &'static str {
        match self {
            Self::En => "en",
            Self::Sk => "sk",
            Self::Cs => "cs",
        }
    }
}

/// `--lang` wins; otherwise the first of these variables that is set decides, English when it names
/// a language Pahreba does not have.
pub fn choose(flag: Option<Code>, env: impl Fn(&str) -> Option<String>) -> Code {
    if let Some(code) = flag {
        return code;
    }
    let value = ["PAHREBA_LANG", "LC_ALL", "LC_MESSAGES", "LANG"]
        .iter()
        .find_map(|name| env(name).filter(|value| !value.is_empty()))
        .unwrap_or_default();
    match value.split(['_', '-', '.', '@']).next().unwrap_or_default().to_ascii_lowercase().as_str() {
        "sk" => Code::Sk,
        "cs" => Code::Cs,
        _ => Code::En,
    }
}

pub struct Lang {
    bundle: FluentBundle<FluentResource>,
    code: Code,
    /// The English detail of other programs is added to an error.
    verbose: bool,
}

/// Longest detail of another program that is repeated.
const DETAIL: usize = 200;

/// A value put into a text.
pub enum Arg<'a> {
    Text(&'a str),
    /// Numbers choose the plural form.
    Number(u64),
}

impl Lang {
    pub fn new(code: Code) -> Self {
        let locales = code.tag().parse().into_iter().collect();
        let mut bundle = FluentBundle::new_concurrent(locales);
        // The invisible marks are exactly what `safe` removes from foreign text.
        bundle.set_use_isolating(false);
        let resource = FluentResource::try_new(code.source().to_owned()).unwrap_or_else(|(partial, _)| partial);
        bundle.add_resource_overriding(resource);
        Self { bundle, code, verbose: false }
    }

    pub fn code(&self) -> Code {
        self.code
    }

    pub fn detailed(mut self, verbose: bool) -> Self {
        self.verbose = verbose;
        self
    }

    /// A translated text, followed with `--verbose` by one line of the detail, which may be English.
    pub fn detail(&self, text: String, detail: &str) -> String {
        if !self.verbose {
            return text;
        }
        let line: String = detail.lines().next().unwrap_or_default().chars().take(DETAIL).collect();
        format!("{text} ({})", safe(&line, false))
    }

    pub fn t(&self, key: &str) -> String {
        self.with(key, &[])
    }

    /// A missing text shows its key, so that the user still sees that something happened.
    pub fn with(&self, key: &str, values: &[(&str, Arg<'_>)]) -> String {
        let Some(pattern) = self.bundle.get_message(key).and_then(|message| message.value()) else {
            return key.to_owned();
        };
        let mut args = FluentArgs::new();
        for (name, value) in values {
            let value = match value {
                Arg::Text(text) => FluentValue::from(*text),
                Arg::Number(number) => FluentValue::from(*number),
            };
            args.set(*name, value);
        }
        let mut errors = Vec::new();
        self.bundle.format_pattern(pattern, Some(&args), &mut errors).into_owned()
    }

    /// A text with one foreign value.
    pub fn about(&self, key: &str, name: &str, foreign: &str) -> String {
        self.with(key, &[(name, Arg::Text(&safe(foreign, false)))])
    }

    pub fn reason(&self, reason: Reason) -> String {
        self.t(match reason {
            Reason::OutsideWorkspace => "reason-outside-workspace",
            Reason::StartsByItself => "reason-starts-by-itself",
            Reason::NotReversible => "reason-not-reversible",
            Reason::NetworkAccess => "reason-network-access",
            Reason::AddressNotFromUser => "reason-address-not-from-user",
            Reason::SendsData => "reason-sends-data",
            Reason::StartsGuest => "reason-starts-guest",
        })
    }

    pub fn deny(&self, reason: DenyReason) -> String {
        self.t(match reason {
            DenyReason::SecretFile => "deny-secret-file",
            DenyReason::ControlFile => "deny-control-file",
            DenyReason::WriteOutside => "deny-write-outside",
            DenyReason::HardLink => "deny-hard-link",
            DenyReason::NetworkAfterForeign => "deny-network-after-foreign",
            DenyReason::BadHost => "deny-bad-host",
            DenyReason::BadAddress => "deny-bad-address",
            DenyReason::BadTarget => "deny-bad-target",
            DenyReason::SecretInContext => "deny-secret-in-context",
            DenyReason::UnknownTool => "deny-unknown-tool",
            DenyReason::GradeTooLow => "deny-grade-too-low",
            DenyReason::RefusedByUser => "deny-refused-by-user",
        })
    }

    pub fn state(&self, state: TaskState) -> String {
        use pahreba_contracts::Exit;
        self.t(match state {
            TaskState::Running => "state-running",
            TaskState::AwaitingApproval | TaskState::Finished(Exit::AwaitingApproval) => "state-waiting",
            TaskState::Interrupted => "state-interrupted",
            TaskState::Finished(Exit::Done) => "state-done",
            TaskState::Finished(Exit::Error | Exit::Usage) => "state-failed",
            TaskState::Finished(Exit::Denied) => "state-denied",
            TaskState::Finished(Exit::Interrupted) => "state-stopped",
        })
    }

    pub fn store_error(&self, error: &StoreError) -> String {
        match error {
            StoreError::Io(detail) if detail.kind() == std::io::ErrorKind::StorageFull => self.t("store-full"),
            StoreError::Io(detail) => self.detail(self.t("store-io"), &detail.to_string()),
            StoreError::Damaged { seq } => self.with("store-damaged", &[("seq", Arg::Number(*seq))]),
            StoreError::Truncated => self.t("store-truncated"),
            StoreError::Running => self.t("store-running"),
            StoreError::FolderBusy => self.t("failure-folder-busy"),
            StoreError::NoSuchTask => self.t("store-no-task"),
            StoreError::NothingToUndo => self.t("store-nothing-to-undo"),
            StoreError::ChangedSince(files) => self.about("store-changed", "files", &files.join(", ")),
        }
    }

    pub fn vault_error(&self, error: &VaultError) -> String {
        match error {
            VaultError::UnknownProvider(_) => self.t("bad-provider"),
            VaultError::BadKey => self.t("vault-bad-key"),
            VaultError::NoKey(provider) => self.about("vault-no-key", "provider", provider),
            VaultError::Unavailable(detail) => self.key_store(detail),
        }
    }

    /// The key store's fixed texts, by what they are about.
    fn key_store(&self, detail: &str) -> String {
        let known = [
            ("locked", "key-store-locked"),
            ("damaged", "key-store-damaged"),
            ("secret service", "key-store-no-service"),
            ("may not be sent", "key-store-wrong-host"),
        ];
        let key = known.iter().find(|(part, _)| detail.contains(part)).map_or("key-store-failed", |(_, key)| key);
        let text = self.with("vault-unavailable", &[("detail", Arg::Text(&self.t(key)))]);
        self.detail(text, detail)
    }

    /// Why the model is not reachable. A missing or unreadable key is said as such.
    fn unreachable(&self, detail: &str) -> String {
        if let Some(rest) = detail.strip_prefix("the key store of the system cannot be used: ") {
            return self.key_store(rest);
        }
        if let Some(provider) = detail.strip_prefix("no key is saved for ") {
            return self.about("vault-no-key", "provider", provider);
        }
        self.detail(self.t("model-unreachable"), detail)
    }

    fn protocol(&self, detail: &str) -> String {
        if detail == "no model is loaded" {
            return self.t("model-none-loaded");
        }
        match detail.strip_prefix("status ").and_then(|status| status.parse().ok()) {
            Some(status) => self.with("model-status", &[("status", Arg::Number(status))]),
            None => self.detail(self.t("model-protocol"), detail),
        }
    }

    pub fn model_error(&self, error: &pahreba_contracts::ModelError) -> String {
        use pahreba_contracts::ModelError as E;
        match error {
            E::Unreachable(detail) => self.unreachable(detail),
            E::Loading => self.t("model-loading"),
            E::Unauthorized => self.t("model-unauthorized"),
            E::ContextTooLong => self.t("model-too-long"),
            E::Busy { retry_after_s: None } => self.t("model-busy"),
            E::Busy { retry_after_s: Some(seconds) } => {
                self.with("model-busy-wait", &[("seconds", Arg::Number(*seconds))])
            }
            E::Interrupted => self.t("model-interrupted"),
            E::Stuck => self.t("model-stuck"),
            E::Protocol(detail) => self.protocol(detail),
        }
    }

    fn limit(&self, limit: LimitKind) -> String {
        self.t(match limit {
            LimitKind::Steps => "limit-steps",
            LimitKind::Time => "limit-time",
            LimitKind::OutputTokens => "limit-output",
        })
    }

    pub fn notice(&self, notice: &Notice) -> String {
        match notice {
            Notice::CloudModel { provider } => self.about("cloud-notice", "provider", provider),
            Notice::LimitNear { limit } => self.with("notice-limit", &[("limit", Arg::Text(&self.limit(*limit)))]),
            Notice::InterruptedEdit { file } => self.about("notice-interrupted-edit", "file", file),
            Notice::UnknownResult => self.t("notice-unknown-result"),
            Notice::Reverted { files, kept_in } => {
                let text = self.about("notice-reverted", "files", &files.join(", "));
                match kept_in {
                    Some(folder) => format!("{text} {}", self.about("notice-kept", "folder", folder)),
                    None => text,
                }
            }
            Notice::RunsLater { files, total } => {
                let files = safe(&files.join(", "), false);
                self.with("notice-runs-later", &[("n", Arg::Number(*total)), ("files", Arg::Text(&files))])
            }
            Notice::NotReverted { files, total } => {
                let files = safe(&files.join(", "), false);
                self.with("notice-not-reverted", &[("n", Arg::Number(*total)), ("files", Arg::Text(&files))])
            }
            Notice::IgnoredNotSaved => self.t("notice-ignored-not-saved"),
            Notice::CannotUndo { files, total } => {
                // "For example" only when the list is not all of them.
                let key = if *total > files.len() as u64 { "notice-cannot-undo" } else { "notice-cannot-undo-all" };
                let files = safe(&files.join(", "), false);
                self.with(key, &[("n", Arg::Number(*total)), ("files", Arg::Text(&files))])
            }
        }
    }

    pub fn failure(&self, failure: &Failure) -> String {
        match failure {
            Failure::Stopped => self.t("stopped"),
            Failure::LimitReached { limit } => self.with("failure-limit", &[("limit", Arg::Text(&self.limit(*limit)))]),
            Failure::Repeating => self.t("failure-repeating"),
            Failure::AnswerTooLong => self.t("failure-answer-too-long"),
            Failure::ModelRefused => self.t("failure-model-refused"),
            Failure::NoAnswer => self.t("failure-no-answer"),
            Failure::CannotSummarize => self.t("failure-cannot-summarize"),
            Failure::SecretInContext => self.t("deny-secret-in-context"),
            Failure::FolderBusy => self.t("failure-folder-busy"),
            Failure::AlreadyFinished => self.t("failure-already-finished"),
            Failure::OtherFolder { folder } => self.about("failure-other-folder", "folder", folder),
            Failure::NothingToContinue => self.t("failure-nothing-to-continue"),
            Failure::Model { error } => self.model_error(error),
            // The journal and the system say a full disk in their own words.
            Failure::Other { detail } if FULL_DISK.iter().any(|words| detail.contains(words)) => {
                self.detail(self.t("store-full"), detail)
            }
            // Errors of the journal and the system, which are English.
            Failure::Other { detail } if self.code == Code::En => safe(detail, false),
            Failure::Other { detail } => self.detail(self.t("failure-internal"), detail),
        }
    }

    pub fn refusal(&self, refusal: &Refusal) -> String {
        match refusal {
            Refusal::UnsupportedSystem => self.t("refusal-system"),
            Refusal::MissingHelper(name) => {
                let name = name.replace("(package ", &format!("({} ", self.t("package")));
                self.about("refusal-helper", "name", &name)
            }
            Refusal::NotAllowed(detail) => self.detail(self.t("refusal-not-allowed"), detail),
            Refusal::Setup(detail) => self.detail(self.t("refusal-setup"), detail),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;

    /// Message name to the sorted variables it uses.
    fn keys(code: Code) -> BTreeMap<String, Vec<String>> {
        let mut out: BTreeMap<String, Vec<String>> = BTreeMap::new();
        let mut last = String::new();
        for line in code.source().lines() {
            if line.starts_with(|ch: char| ch.is_ascii_lowercase()) {
                last = line.split(' ').next().unwrap().to_owned();
                assert!(out.insert(last.clone(), Vec::new()).is_none(), "{last} twice in {code:?}");
            }
            if line.starts_with('#') {
                continue;
            }
            let variables = out.entry(last.clone()).or_default();
            for part in line.split('$').skip(1) {
                variables.push(part.chars().take_while(|ch| ch.is_ascii_alphabetic()).collect());
            }
            variables.sort();
            variables.dedup();
        }
        out.remove("");
        out
    }

    #[test]
    fn all_languages_have_the_same_texts() {
        assert_eq!(keys(Code::En), keys(Code::Sk));
        assert_eq!(keys(Code::En), keys(Code::Cs));
        for code in Code::ALL {
            assert!(FluentResource::try_new(code.source().to_owned()).is_ok(), "{code:?}");
            assert!(!code.source().contains(['\u{2013}', '\u{2014}']), "long dash in {code:?}");
        }
    }

    #[test]
    fn every_key_in_the_code_exists() {
        let sources = [
            include_str!("app.rs"),
            include_str!("approval.rs"),
            include_str!("commands.rs"),
            include_str!("follow.rs"),
            include_str!("help.rs"),
            include_str!("lang.rs"),
            include_str!("launch.rs"),
            include_str!("main.rs"),
            include_str!("raw.rs"),
            include_str!("render.rs"),
            include_str!("session_task.rs"),
            include_str!("sessions.rs"),
            include_str!("task.rs"),
            include_str!("branch.rs"),
            include_str!("export.rs"),
            include_str!("search.rs"),
            include_str!("wait.rs"),
        ];
        let known = keys(Code::En);
        let mut found = 0;
        for source in sources {
            let code = source.split("#[cfg(test)]").next().unwrap();
            for call in [".t(\"", ".about(\"", ".with(\"", "own(\"", "field(\""] {
                for part in code.split(call).skip(1) {
                    let key = part.split('"').next().unwrap();
                    assert!(known.contains_key(key), "no text for {key}");
                    found += 1;
                }
            }
        }
        assert!(found > 80, "{found}");
    }

    #[test]
    fn every_reason_and_denial_has_a_text() {
        use DenyReason as D;
        use Reason as R;
        let reasons = [
            R::OutsideWorkspace,
            R::StartsByItself,
            R::NotReversible,
            R::NetworkAccess,
            R::AddressNotFromUser,
            R::SendsData,
        ];
        let denials = [
            D::SecretFile,
            D::ControlFile,
            D::WriteOutside,
            D::HardLink,
            D::NetworkAfterForeign,
            D::BadHost,
            D::SecretInContext,
            D::UnknownTool,
            D::GradeTooLow,
            D::RefusedByUser,
        ];
        for code in Code::ALL {
            let lang = Lang::new(code);
            let texts: Vec<String> = reasons
                .map(|reason| lang.reason(reason))
                .into_iter()
                .chain(denials.map(|reason| lang.deny(reason)))
                .collect();
            for text in texts {
                assert!(!text.starts_with("reason-") && !text.starts_with("deny-"), "{code:?}: {text}");
            }
        }
    }

    #[test]
    fn plurals_are_right_and_without_marks() {
        let bytes = |code, n| Lang::new(code).with("data-bytes", &[("bytes", Arg::Number(n))]);
        assert_eq!(bytes(Code::En, 1), "1 byte");
        assert_eq!(bytes(Code::En, 2), "2 bytes");
        for (n, sk, cs) in [(1, "1 bajt", "1 bajt"), (3, "3 bajty", "3 bajty"), (5, "5 bajtov", "5 bajtů")] {
            assert_eq!(bytes(Code::Sk, n), sk);
            assert_eq!(bytes(Code::Cs, n), cs);
        }
    }

    #[test]
    fn language_order() {
        let env = |pairs: &'static [(&str, &str)]| {
            move |name: &str| pairs.iter().find(|(key, _)| *key == name).map(|(_, value)| (*value).to_owned())
        };
        assert_eq!(choose(None, env(&[("LANG", "sk_SK.UTF-8")])), Code::Sk);
        assert_eq!(choose(None, env(&[("LC_MESSAGES", "cs_CZ"), ("LANG", "sk_SK")])), Code::Cs);
        assert_eq!(choose(None, env(&[("LC_ALL", "C"), ("LANG", "sk_SK")])), Code::En);
        assert_eq!(choose(None, env(&[("LC_ALL", ""), ("LANG", "sk")])), Code::Sk);
        assert_eq!(choose(None, env(&[("PAHREBA_LANG", "cs"), ("LC_ALL", "sk")])), Code::Cs);
        assert_eq!(choose(Some(Code::En), env(&[("PAHREBA_LANG", "cs")])), Code::En);
        assert_eq!(choose(None, env(&[])), Code::En);
    }

    #[test]
    fn a_full_disk_is_called_a_full_disk() {
        for (code, word) in [(Code::En, "disk is full"), (Code::Sk, "plný"), (Code::Cs, "plný")] {
            let lang = Lang::new(code);
            let full = std::io::Error::new(std::io::ErrorKind::StorageFull, "x");
            assert!(lang.store_error(&StoreError::Io(full)).contains(word), "{code:?}");
            let journal = "the journal could not be written: database or disk is full".to_owned();
            assert!(lang.failure(&Failure::from(journal)).contains(word), "{code:?}");
        }
    }
}
