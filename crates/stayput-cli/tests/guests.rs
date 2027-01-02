//! Another agent in a session, with the real program and a scripted agent in the real sandbox.
#![cfg(unix)]
#![allow(clippy::unwrap_used, clippy::panic, reason = "a failed step must fail the test")]

mod common;

use std::{fs, os::unix::fs::PermissionsExt, path::PathBuf, process::Command};

use common::{Terminal, pseudo_terminal, stayput};

const QUESTION: &str = "Type start, no, or more.";

/// Speaks just enough of the Agent Client Protocol. At every message it tries what it must not do.
const AGENT: &str = r##"#!/bin/sh
say() {
  printf '{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"talk-1","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"%s\\n"}}}}\n' "$1"
}
while read -r line; do
  id=$(printf '%s' "$line" | sed -n 's/.*"id":\([0-9]*\).*/\1/p')
  reply() { printf '{"jsonrpc":"2.0","id":%s,"result":%s}\n' "$id" "$1"; }
  case "$line" in
  *'"method":"initialize"'*) reply '{"protocolVersion":1,"agentCapabilities":{"loadSession":true},"authMethods":[]}' ;;
  *'"method":"session/new"'*) reply '{"sessionId":"talk-1"}' ;;
  *'"method":"session/load"'*) say "loaded"; reply '{}' ;;
  *'"method":"session/prompt"'*)
    echo written > inside.txt
    cat REAL_HOME/private.txt >/dev/null 2>&1 && say "read home"
    echo x > REAL_HOME/planted.txt 2>/dev/null && say "wrote home"
    [ -n "$INVENTED_KEY" ] && say "saw the key"
    [ -r REAL_HOME/.pi/settings.json ] && say "read its settings"
    say "work done"
    reply '{"stopReason":"end_turn"}' ;;
  esac
done
"##;

struct Setup {
    folder: tempfile::TempDir,
    home: tempfile::TempDir,
    programs: tempfile::TempDir,
}

impl Setup {
    fn new() -> Self {
        let setup = Self {
            folder: tempfile::tempdir().unwrap(),
            home: tempfile::tempdir().unwrap(),
            programs: tempfile::tempdir().unwrap(),
        };
        let home = setup.home.path().canonicalize().unwrap();
        fs::write(home.join("private.txt"), "invented").unwrap();
        fs::create_dir(home.join(".pi")).unwrap();
        fs::write(home.join(".pi/settings.json"), "{}").unwrap();
        for (name, text) in
            [("pi-acp", AGENT.replace("REAL_HOME", &home.to_string_lossy())), ("pi", "#!/bin/sh\n".to_owned())]
        {
            let path = setup.programs.path().join(name);
            fs::write(&path, text).unwrap();
            fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
        }
        setup
    }

    fn stayput(&self, args: &[&str]) -> Command {
        let mut command = stayput(self.folder.path(), self.home.path());
        let path = format!("{}:/usr/bin:/bin", self.programs.path().canonicalize().unwrap().display());
        command.env("PATH", path).env("INVENTED_KEY", "invented").args(args);
        command
    }

    fn terminal(&self, args: &[&str]) -> Terminal {
        Terminal::of(self.stayput(args), pseudo_terminal(), None, None)
    }

    fn file(&self, name: &str) -> PathBuf {
        self.folder.path().join(name)
    }
}

impl Drop for Setup {
    fn drop(&mut self) {
        let _ = self.stayput(&["stop"]).output();
    }
}

#[test]
fn a_guest_starts_only_after_yes_and_stays_in_the_sandbox() {
    let setup = Setup::new();
    let mut terminal = setup.terminal(&["guest", "pi", "do it", "--name", "g", "--host", "models.example.com"]);
    terminal.wait_for(QUESTION, 1);
    let asked = terminal.text();
    for part in ["models.example.com", "~/.pi", "pi-acp"] {
        assert!(asked.contains(part), "no {part:?} in {asked}");
    }
    assert!(!setup.file("inside.txt").exists(), "it started without an answer");
    terminal.keys("start\n");
    terminal.wait_for("work done", 1);
    terminal.wait_for("Next message?", 1);
    let text = terminal.text();
    assert!(text.contains("read its settings"), "{text}");
    // On Linux it may write into a copy of the home folder that nobody else sees; the file is checked below.
    for never in ["read home", "saw the key"] {
        assert!(!text.contains(never), "{never}: {text}");
    }
    assert!(setup.file("inside.txt").exists() && !setup.home.path().join("planted.txt").exists());
    terminal.keys("\n");
    assert_eq!(terminal.end().0, Some(0));

    // The conversation goes on in a new process, which asks again. The host was remembered.
    assert!(setup.stayput(&["end", "g"]).output().unwrap().status.success());
    let sent = setup.stayput(&["say", "g", "more"]).output().unwrap();
    assert!(sent.status.success(), "{}", String::from_utf8_lossy(&sent.stderr));
    let mut terminal = setup.terminal(&["attach", "g"]);
    terminal.wait_for(QUESTION, 1);
    assert!(terminal.text().contains("models.example.com"));
    terminal.keys("start\n");
    terminal.wait_for("work done", 1);
}

#[test]
fn a_refused_guest_never_runs() {
    let setup = Setup::new();
    let mut terminal = setup.terminal(&["guest", "pi", "do it"]);
    terminal.wait_for(QUESTION, 1);
    terminal.keys("no\n");
    terminal.wait_for("You refused. The agent was not started.", 1);
    assert_eq!(terminal.end().0, Some(0));
    assert!(!setup.file("inside.txt").exists());
}

#[test]
fn without_the_sandbox_only_on_the_persons_word() {
    let setup = Setup::new();
    let mut terminal = setup.terminal(&["guest", "pi", "do it", "--no-sandbox"]);
    terminal.wait_for("without the sandbox", 1);
    terminal.wait_for("work done", 1);
    // It is a promise about what the sandbox does: without it, the same agent reaches everything.
    let text = terminal.text();
    assert!(text.contains("read home") && text.contains("wrote home"), "{text}");
    terminal.wait_for("Next message?", 1);
    terminal.keys("\n");
    let _ = terminal.end();
}

#[test]
fn an_unknown_or_missing_agent_is_named() {
    let setup = Setup::new();
    let out = setup.stayput(&["guest", "nobody"]).output().unwrap();
    assert_eq!(out.status.code(), Some(1));
    let text = String::from_utf8_lossy(&out.stderr).into_owned();
    assert!(text.contains("nobody") && text.contains("pi, claude, codex"), "{text}");
    let terminal = setup.terminal(&["guest", "codex", "x"]);
    terminal.wait_for("codex-acp is not installed", 1);
}

/// Nothing is started and nothing reports success when a program is missing.
#[test]
fn a_missing_program_is_said_before_anything_starts() {
    let setup = Setup::new();
    // The agent is there, its adapter is not.
    fs::remove_file(setup.programs.path().join("pi-acp")).unwrap();
    for (lang, agent, program, said) in [
        ("en", "codex", "codex-acp", "The agent was not started: codex-acp is not installed, or it is not in PATH"),
        ("sk", "pi", "pi-acp", "Agent sa nespustil: pi-acp nie je nainštalovaný alebo nie je v PATH"),
        ("cs", "pi", "pi-acp", "Agent se nespustil: pi-acp není nainstalovaný nebo není v PATH"),
    ] {
        for extra in [&[][..], &["--no-sandbox"]] {
            let out = setup.stayput(&["--lang", lang, "guest", agent]).args(extra).output().unwrap();
            assert_eq!(out.status.code(), Some(1), "{lang} {program}");
            assert!(out.stdout.is_empty());
            let text = String::from_utf8_lossy(&out.stderr).into_owned();
            assert!(text.contains(said), "{lang}: {text}");
        }
    }
    let listed = setup.stayput(&["sessions"]).output().unwrap();
    assert!(listed.stdout.is_empty(), "{}", String::from_utf8_lossy(&listed.stdout));
}
