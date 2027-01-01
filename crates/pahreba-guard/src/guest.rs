//! CONTRACT: only the lead architect changes this file.
//!
//! A guest is another agent that runs for hours with both pipes open. Its policy comes only from
//! a permit for `StartGuest`, which the Guard gives only after a person approved it.

use std::{
    io::{Read, Write},
    path::{Path, PathBuf},
    time::Duration,
};

use pahreba_contracts::{DenyReason, Effect, PathClass};

use crate::{
    paths::{classify, is_invisible, parts},
    permit::Permit,
    sandbox::RunEnd,
};

/// Folders below the home folder that hold keys, logins or Pahreba's own data. No settings folder
/// may be one of them, lie inside one or contain one. The sandbox also resolves their links.
pub const SECRET_PLACES: &[&str] = &[
    ".pahreba",
    ".ssh",
    ".aws",
    ".gnupg",
    ".kube",
    ".docker",
    ".azure",
    ".password-store",
    ".config/gh",
    ".config/gcloud",
    ".config/op",
    ".config/sops",
    ".config/google-chrome",
    ".config/chromium",
    ".mozilla",
    ".local/share/keyrings",
    "Library/Keychains",
    "Library/Cookies",
    "Library/Application Support/Google/Chrome",
    "Library/Application Support/Firefox",
];

/// Folders from which the system or a shell starts programs by itself, outside any sandbox. A
/// guest that may write there is not held.
const RUNS_FROM: &[&str] = &[
    "bin",
    ".local/bin",
    ".local/share/systemd",
    ".config/systemd",
    ".config/autostart",
    ".config/fish",
    ".config/git",
    "Library/LaunchAgents",
];

/// May a guest read and write this folder, given relative to the home folder? It judges names
/// only. The sandbox asks again for the real place, after links are resolved.
///
/// # Errors
/// Why the folder is never opened to a guest.
pub fn check_settings(folder: &str) -> Result<(), DenyReason> {
    if folder.chars().any(|c| c.is_control() || is_invisible(c)) {
        return Err(DenyReason::BadTarget);
    }
    let elsewhere = folder.starts_with(['/', '\\', '~']) || folder.chars().nth(1) == Some(':');
    if elsewhere || folder.split(['/', '\\']).any(|part| part == "..") {
        return Err(DenyReason::WriteOutside);
    }
    let asked = parts(folder, false);
    // Nothing is left of `.` and the empty name: the home folder itself.
    if asked.is_empty() {
        return Err(DenyReason::BadTarget);
    }
    for class in [classify(folder), classify(&format!("{folder}/x"))] {
        match class {
            PathClass::Secret => return Err(DenyReason::SecretFile),
            PathClass::Control => return Err(DenyReason::ControlFile),
            PathClass::Ordinary | PathClass::StartsByItself => {}
        }
    }
    let touches = |place: &&str| {
        let place = parts(place, false);
        place.starts_with(&asked) || asked.starts_with(&place)
    };
    if SECRET_PLACES.iter().any(touches) {
        return Err(DenyReason::SecretFile);
    }
    if RUNS_FROM.iter().any(touches) {
        return Err(DenyReason::ControlFile);
    }
    Ok(())
}

/// May a key be given to a guest in a variable of this name? Names that decide which program or
/// library runs, where the home folder is or where the network goes are not for keys.
#[must_use]
pub fn is_key_variable(name: &str) -> bool {
    let plain = |c: char| c.is_ascii_alphanumeric() || c == '_';
    let upper = name.to_ascii_uppercase();
    let steers = ["PATH", "HOME", "TMPDIR", "SHELL", "IFS", "ENV", "BASH_ENV", "NODE_OPTIONS", "NODE_PATH"];
    let begins = ["LD_", "DYLD_", "PYTHON", "PERL5", "RUBYLIB", "RUBYOPT", "GIT_", "PAHREBA_"];
    (1..=64).contains(&name.len())
        && name.chars().all(plain)
        && !name.starts_with(|first: char| first.is_ascii_digit())
        && !steers.contains(&upper.as_str())
        && !begins.iter().any(|start| upper.starts_with(start))
        && !upper.ends_with("_PROXY")
}

/// Facts about this computer and the agent's entry, collected by the program that starts the
/// guest. Not influenced by a model.
#[derive(Clone, Debug)]
pub struct GuestEnvironment {
    /// The home folder that the settings paths are relative to.
    pub home: PathBuf,
    /// Empty folder for temporary files.
    pub scratch: PathBuf,
    pub args: Vec<String>,
    /// The program's runtime (Node, global packages). Read and run only; no secrets in there.
    pub read_only: Vec<PathBuf>,
    /// The environment of the guest. The sandbox sets `HOME`, `TMPDIR` and the proxy itself.
    pub env: Vec<(String, String)>,
}

#[derive(Debug)]
pub struct GuestPolicy {
    program: PathBuf,
    workspace: PathBuf,
    settings: Vec<String>,
    hosts: Vec<String>,
    environment: GuestEnvironment,
}

impl Permit {
    /// `None` when the permit is not for a guest.
    #[must_use]
    pub fn guest_policy(&self, environment: &GuestEnvironment) -> Option<GuestPolicy> {
        match self.effect() {
            Effect::StartGuest { program, folder, settings, hosts, .. } => Some(GuestPolicy {
                program: program.into(),
                workspace: folder.path.clone(),
                settings: settings.clone(),
                hosts: hosts.clone(),
                environment: environment.clone(),
            }),
            _ => None,
        }
    }
}

impl GuestPolicy {
    #[must_use]
    pub fn program(&self) -> &Path {
        &self.program
    }
    /// The working folder, read and write.
    #[must_use]
    pub fn workspace(&self) -> &Path {
        &self.workspace
    }
    /// Relative to the home folder.
    #[must_use]
    pub fn settings(&self) -> &[String] {
        &self.settings
    }
    /// Empty: no network.
    #[must_use]
    pub fn hosts(&self) -> &[String] {
        &self.hosts
    }
    #[must_use]
    pub fn environment(&self) -> &GuestEnvironment {
        &self.environment
    }
}

/// What a sandbox does for a running guest.
pub trait GuestProcess: Send {
    /// Kills the guest and everything it started. Returns when nothing of it is alive. Calling it
    /// again does nothing.
    fn stop(&mut self);
    /// Waits at most `limit` for the guest to end by itself. `None`: it still runs.
    fn wait(&mut self, limit: Duration) -> Option<RunEnd>;
}

/// A guest that runs. Dropping it stops everything.
pub struct Running {
    stdin: Option<Box<dyn Write + Send>>,
    stdout: Option<Box<dyn Read + Send>>,
    process: Box<dyn GuestProcess>,
}

impl Running {
    /// For sandbox backends.
    #[must_use]
    pub fn new(stdin: Box<dyn Write + Send>, stdout: Box<dyn Read + Send>, process: Box<dyn GuestProcess>) -> Self {
        Self { stdin: Some(stdin), stdout: Some(stdout), process }
    }

    /// Once. Dropping the writer closes the guest's input.
    pub fn take_stdin(&mut self) -> Option<Box<dyn Write + Send>> {
        self.stdin.take()
    }

    /// Once. It ends when the guest and everything it started has ended.
    pub fn take_stdout(&mut self) -> Option<Box<dyn Read + Send>> {
        self.stdout.take()
    }

    pub fn stop(&mut self) {
        self.process.stop();
    }

    pub fn wait(&mut self, limit: Duration) -> Option<RunEnd> {
        self.process.wait(limit)
    }
}

impl std::fmt::Debug for Running {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        out.write_str("Running")
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        self.process.stop();
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use pahreba_contracts::{Grade, Label, Reason, Root, Target};

    use super::*;
    use crate::{Context, Verdict, decide};

    #[test]
    fn every_bad_settings_path_is_refused() {
        use DenyReason as D;
        for (folder, why) in [
            ("/etc", D::WriteOutside),
            ("/Users/ana/.pi", D::WriteOutside),
            ("~/.pi", D::WriteOutside),
            ("C:\\x", D::WriteOutside),
            ("..", D::WriteOutside),
            (".pi/../.ssh", D::WriteOutside),
            ("", D::BadTarget),
            (".", D::BadTarget),
            ("./.", D::BadTarget),
            (".pi\n", D::BadTarget),
            (".p\u{200c}i", D::BadTarget),
            (".ssh", D::SecretFile),
            (".SSH/keys", D::SecretFile),
            (".aws", D::SecretFile),
            (".gnupg", D::SecretFile),
            (".config", D::SecretFile),
            (".config/gh", D::SecretFile),
            (".config/gcloud/x", D::SecretFile),
            (".local", D::SecretFile),
            (".local/share", D::SecretFile),
            (".local/share/keyrings", D::SecretFile),
            ("Library", D::SecretFile),
            ("library/keychains", D::SecretFile),
            ("Library/Application Support", D::SecretFile),
            (".password-store", D::SecretFile),
            (".pi/.env", D::SecretFile),
            (".pahreba", D::SecretFile),
            (".PAHREBA/sessions", D::SecretFile),
            ("code/.pahreba", D::SecretFile),
            ("code/.git", D::ControlFile),
            ("Library/LaunchAgents", D::ControlFile),
            (".config/autostart", D::ControlFile),
            (".local/bin", D::ControlFile),
        ] {
            assert_eq!(check_settings(folder), Err(why), "{folder}");
        }
        for folder in [
            ".pi",
            ".claude",
            ".codex",
            ".gemini",
            ".config/opencode",
            ".local/share/opencode",
            ".local/state/opencode",
            ".cache/opencode",
        ] {
            assert_eq!(check_settings(folder), Ok(()), "{folder}");
        }
    }

    struct Start {
        program: &'static str,
        folder: Target,
        settings: &'static str,
        hosts: &'static [&'static str],
        keys: &'static [&'static str],
    }

    fn workspace() -> Target {
        Target { root: Root::Workspace, path: PathBuf::from("/w"), shown: String::new(), asked: None, links: 1 }
    }

    fn good() -> Start {
        Start {
            program: "/usr/bin/pi-acp",
            folder: workspace(),
            settings: ".pi",
            hosts: &["api.example.com"],
            keys: &["A_TOKEN"],
        }
    }

    fn answer(start: Start, grade: Grade, label: Label) -> Result<Reason, DenyReason> {
        let effect = Effect::StartGuest {
            agent: "pi".into(),
            program: start.program.into(),
            folder: start.folder,
            settings: vec![start.settings.into()],
            hosts: start.hosts.iter().map(|&host| host.into()).collect(),
            keys: start.keys.iter().map(|&key| key.into()).collect(),
        };
        match decide(&Context { label, user_urls: &[], grade }, effect) {
            Verdict::Allow(_) => panic!("a guest never starts without a person"),
            Verdict::Ask(pending) => {
                assert!(!pending.request().reversible);
                Ok(pending.request().reason)
            }
            Verdict::Deny { reason, .. } => Err(reason),
        }
    }

    #[test]
    fn a_key_goes_only_into_a_variable_that_steers_nothing() {
        for good in ["GITHUB_TOKEN", "API_KEY_2", "_x", "PERPLEXITY_API_KEY", "gitlab_token"] {
            assert!(is_key_variable(good), "{good}");
        }
        for bad in [
            "",
            "2A",
            "A-B",
            "A=B",
            "A\0B",
            "KĽÚČ",
            "PATH",
            "Home",
            "LD_PRELOAD",
            "DYLD_INSERT_LIBRARIES",
            "NODE_OPTIONS",
            "https_proxy",
            "NO_PROXY",
            "PYTHONPATH",
            "GIT_SSH_COMMAND",
            "BASH_ENV",
        ] {
            assert!(!is_key_variable(bad), "{bad}");
        }
        assert!(!is_key_variable(&"A".repeat(65)));
    }

    #[test]
    fn a_guest_is_asked_about_or_refused() {
        use DenyReason as D;
        for label in [Label::USER, Label::FOREIGN] {
            assert_eq!(answer(good(), Grade::A, label), Ok(Reason::StartsGuest));
            assert_eq!(answer(Start { hosts: &[], ..good() }, Grade::A, label), Ok(Reason::StartsGuest));
        }
        assert_eq!(answer(good(), Grade::B, Label::USER), Err(D::GradeTooLow));
        let inner = Target { shown: "src".into(), path: PathBuf::from("/w/src"), ..workspace() };
        let outside = Target { root: Root::Outside, shown: "/w".into(), ..workspace() };
        let own = Target { path: PathBuf::from("/h/.pahreba"), ..workspace() };
        for (start, why) in [
            (Start { folder: inner, ..good() }, D::BadTarget),
            (Start { folder: outside, ..good() }, D::WriteOutside),
            (Start { folder: own, ..good() }, D::SecretFile),
            (Start { program: "pi-acp", ..good() }, D::BadTarget),
            (Start { program: "/w/agent", ..good() }, D::BadTarget),
            (Start { program: "/usr/../w/agent", ..good() }, D::BadTarget),
            (Start { settings: ".ssh", ..good() }, D::SecretFile),
            (Start { hosts: &["localhost"], ..good() }, D::BadHost),
            (Start { keys: &["A_TOKEN", "LD_PRELOAD"], ..good() }, D::BadTarget),
            (Start { keys: &["A TOKEN"], ..good() }, D::BadTarget),
            (Start { hosts: &["api.example.com", "10.0.0.1"], ..good() }, D::BadHost),
            (Start { hosts: &["*.example.com"], ..good() }, D::BadHost),
        ] {
            assert_eq!(answer(start, Grade::A, Label::USER), Err(why));
        }
    }
}
