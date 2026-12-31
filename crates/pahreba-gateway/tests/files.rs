//! Questions about folders, the changes of a repository nobody trusts, and the files of the app.
#![allow(clippy::unwrap_used, clippy::panic, clippy::expect_used, reason = "a failed step must fail the test")]
#![allow(unsafe_code, reason = "the tests end processes of their own")]
#![cfg(unix)]

#[allow(dead_code, reason = "each test binary uses a part")]
mod support;

use std::{
    fs,
    os::unix::fs::{PermissionsExt, symlink},
    path::{Path, PathBuf},
    process::Command,
    sync::Arc,
    time::{Duration, Instant},
};

use pahreba_contracts::gateway::{GatewayError, Query, Reply, Right};
use pahreba_gateway::{Embedded, Folder};
use support::*;

#[test]
fn role() {
    support::role();
}

fn write(folder: &Path, name: &str, text: impl AsRef<[u8]>) {
    let path = folder.join(name);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

/// A gateway with one session in `work`, and a client that may only read.
struct Asked {
    _gateway: Running,
    client: Client,
}

impl Asked {
    fn new(world: &World, work: &Path) -> Self {
        world.session("s1", work);
        let gateway = world.serve();
        let client = Client::enter(gateway.address, &world.device(Right::Read).1);
        Self { _gateway: gateway, client }
    }

    fn file(&mut self, path: &str) -> Reply {
        self.client.ask(Query::File { session: "s1".into(), path: path.into() })
    }

    fn tree(&mut self, path: &str) -> Vec<String> {
        match self.client.ask(Query::Tree { session: "s1".into(), path: path.into() }) {
            Reply::Tree { entries } => {
                entries.into_iter().map(|e| if e.folder { e.name + "/" } else { e.name }).collect()
            }
            other => panic!("no tree: {other:?}"),
        }
    }

    fn changes(&mut self) -> (String, bool) {
        match self.client.ask(Query::Changes { session: "s1".into() }) {
            Reply::Changes { diff, cut } => (diff, cut),
            other => panic!("no changes: {other:?}"),
        }
    }
}

#[test]
fn only_the_folder_of_a_session_and_nothing_secret_is_shown() {
    let world = World::new();
    let work = world.folder("work");
    let outside = world.folder("outside");
    write(&outside, "other.txt", "OUTSIDE");
    write(&work, "src/main.rs", "fn main() {}\n");
    write(&work, "README.md", "hello\n");
    for secret in [".env", "src/.env.local", "key.PEM", ".ssh/config", "auth.json", "id_rsa", "env~1"] {
        write(&work, secret, "SECRET");
    }
    write(&work, ".git/config", "SECRET");
    write(&work, ".git/COMMIT_EDITMSG", "SECRET");
    write(&work, ".pahreba/journal", "SECRET");
    write(&work, "sub/.GIT/config", "SECRET");
    symlink(&outside, work.join("out")).unwrap();
    symlink(outside.join("other.txt"), work.join("out.txt")).unwrap();
    symlink(".env", work.join("innocent.txt")).unwrap();
    symlink(".git", work.join("notes")).unwrap();
    symlink("src", work.join("code")).unwrap();
    symlink("nowhere", work.join("dangling")).unwrap();
    fs::hard_link(outside.join("other.txt"), work.join("hard.txt")).unwrap();
    assert!(Command::new("mkfifo").arg(work.join("pipe")).status().unwrap().success());
    let mut asked = Asked::new(&world, &work);

    assert_eq!(asked.tree(""), ["code/", "src/", "sub/", "README.md", "hard.txt", "pipe"]);
    assert_eq!(asked.tree("src"), ["main.rs"]);
    assert_eq!(asked.tree("sub"), Vec::<String>::new());
    assert_eq!(asked.file("code/main.rs"), Reply::File { text: Some("fn main() {}\n".into()), bytes: 13, cut: false });

    use GatewayError::{Failed, NotAllowed, SecretFile};
    for (path, why) in [
        (".env", SecretFile),
        (".ENV.", SecretFile),
        ("src/.env.local", SecretFile),
        ("key.PEM", SecretFile),
        (".ssh/config", SecretFile),
        ("auth.json", SecretFile),
        ("id_rsa", SecretFile),
        ("env~1", SecretFile),
        ("innocent.txt", SecretFile),
        ("hard.txt", SecretFile),
        (".git/config", NotAllowed),
        (".git/COMMIT_EDITMSG", NotAllowed),
        (".Git./config", NotAllowed),
        ("sub/.GIT/config", NotAllowed),
        ("notes/config", NotAllowed),
        (".pahreba/journal", SecretFile),
        ("out.txt", NotAllowed),
        ("out/other.txt", NotAllowed),
        ("../outside/other.txt", NotAllowed),
        ("src/../../outside/other.txt", NotAllowed),
        ("/etc/hosts", NotAllowed),
        ("src//main.rs", NotAllowed),
        ("./README.md", NotAllowed),
        ("src\\..\\..\\outside", NotAllowed),
        ("README.md\0", NotAllowed),
        ("dangling", Failed),
        ("pipe", Failed),
        ("src", Failed),
        ("absent", Failed),
    ] {
        assert_eq!(failed(asked.file(path)), why, "{path:?}");
    }
    for path in ["..", "out", ".git", "notes", "/", ".ssh"] {
        let reply = asked.client.ask(Query::Tree { session: "s1".into(), path: path.into() });
        assert!(matches!(reply, Reply::Failed { .. }), "{path}: {reply:?}");
    }
    for session in ["s2", "", "../sessions/s1", "s"] {
        let reply = asked.client.ask(Query::File { session: session.into(), path: "README.md".into() });
        assert_eq!(failed(reply), GatewayError::NoSession, "{session}");
    }
}

#[test]
fn a_session_in_a_wide_folder_does_not_show_the_gateway_or_the_sessions() {
    let world = World::new();
    let mut asked = Asked::new(&world, &world.root());
    assert_eq!(asked.tree(""), Vec::<String>::new());
    for path in ["gateway/window.json", "gateway/devices.json", "sessions/s1/events.jsonl"] {
        assert_eq!(failed(asked.file(path)), GatewayError::NotAllowed, "{path}");
    }
}

#[test]
fn files_are_limited_and_only_text_is_shown() {
    let world = World::new();
    let work = world.folder("work");
    // The cut falls into the middle of a two-byte letter.
    write(&work, "long.txt", format!("a{}", "é".repeat(700_000)));
    write(&work, "binary", [1, 0, 2]);
    write(&work, "latin1", [b'a', 0xE9, b'b']);
    let mut asked = Asked::new(&world, &work);
    let Reply::File { text, bytes, cut } = asked.file("long.txt") else { panic!("no file") };
    assert_eq!((text.unwrap().len(), bytes, cut), (1024 * 1024 - 1, 1_400_001, true));
    for name in ["binary", "latin1"] {
        assert_eq!(asked.file(name), Reply::File { text: None, bytes: 3, cut: false }, "{name}");
    }
}

/// git as a person would use it, with nothing from this computer.
fn git(folder: &Path, args: &[&str]) {
    let status = Command::new("git")
        .args(["-c", "user.name=t", "-c", "user.email=t@example.invalid", "-c", "init.defaultBranch=main"])
        .args(["-c", "protocol.file.allow=always", "-c", "commit.gpgsign=false"])
        .args(args)
        .current_dir(folder)
        .env("HOME", folder)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .output()
        .unwrap();
    assert!(status.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&status.stderr));
}

fn repository(folder: &Path, files: &[(&str, &str)]) {
    git(folder, &["init", "-q"]);
    for (name, text) in files {
        write(folder, name, text);
    }
    git(folder, &["add", "-A", "-f"]);
    git(folder, &["commit", "-q", "-m", "start"]);
}

#[test]
fn changes_since_the_last_commit_with_new_files_and_without_secrets() {
    let world = World::new();
    let work = world.folder("work");
    repository(
        &work,
        &[
            ("a.txt", "one\n"),
            ("gone.txt", "bye\n"),
            (".env", "OLD=1\n"),
            ("old.pem", "OLD\n"),
            (".gitignore", "*.log\n"),
        ],
    );
    write(&work, "a.txt", "two\n");
    fs::remove_file(work.join("gone.txt")).unwrap();
    write(&work, ".env", "SECRET=2\n");
    fs::remove_file(work.join("old.pem")).unwrap();
    write(&work, "new/file.txt", "fresh\nlines");
    write(&work, "new/.env.local", "SECRET=3\n");
    write(&work, "staged.txt", "staged\n");
    git(&work, &["add", "staged.txt"]);
    write(&work, "trace.log", "ignored\n");
    write(&work, ".git/info/exclude", "private.txt\n");
    write(&work, "private.txt", "excluded\n");
    write(&work, "blob", [0, 1, 2]);
    write(&world.root(), "far.txt", "SECRET outside");
    symlink(world.root().join("far.txt"), work.join("link")).unwrap();
    fs::hard_link(world.root().join("far.txt"), work.join("twin")).unwrap();
    let index = fs::read(work.join(".git/index")).unwrap();
    let mut asked = Asked::new(&world, &work);
    let (diff, cut) = asked.changes();
    assert!(!cut);
    for wanted in [
        "-one\n+two\n",
        "-bye\n",
        "+++ b/new/file.txt\n@@ -0,0 +1,2 @@\n+fresh\n+lines\n\\ No newline",
        "+staged\n",
        "Binary files /dev/null and b/blob differ",
    ] {
        assert!(diff.contains(wanted), "{wanted:?} is missing in:\n{diff}");
    }
    for unwanted in ["SECRET", "OLD", ".env", "old.pem", "ignored", "excluded", "far.txt", "twin", "b/link"] {
        assert!(!diff.contains(unwanted), "{unwanted:?} in:\n{diff}");
    }
    // Nothing in the repository was touched.
    assert_eq!(fs::read(work.join(".git/index")).unwrap(), index);
    assert_eq!(fs::read_dir(&world.gateway).unwrap().filter(|e| e.as_ref().unwrap().path().is_dir()).count(), 0);
}

#[test]
fn changes_of_a_subfolder_a_worktree_and_a_repository_without_commits() {
    let world = World::new();
    let main = world.folder("main");
    repository(&main, &[("top.txt", "top\n"), ("part/in.txt", "in\n")]);
    write(&main, "top.txt", "TOP CHANGED\n");
    write(&main, "part/in.txt", "in changed\n");
    write(&main, "part/new.txt", "new\n");
    write(&main, "beside.txt", "BESIDE\n");
    git(&main, &["worktree", "add", "-q", "../tree", "-b", "side"]);
    let tree = world.root().join("tree");
    write(&tree, "top.txt", "in the worktree\n");
    let fresh = world.folder("fresh");
    git(&fresh, &["init", "-q"]);
    write(&fresh, "first.txt", "first\n");
    let gateway = world.serve();
    let mut client = Client::enter(gateway.address, &world.window_token());
    let mut changes = |id: &str, folder: &Path| {
        world.session(id, folder);
        client.ask(Query::Changes { session: id.into() })
    };

    let Reply::Changes { diff, .. } = changes("s1", &main.join("part")) else { panic!("no changes") };
    assert!(diff.contains("+in changed") && diff.contains("+++ b/in.txt") && diff.contains("+++ b/new.txt"), "{diff}");
    assert!(!diff.contains("TOP") && !diff.contains("BESIDE"), "{diff}");
    let Reply::Changes { diff, .. } = changes("s2", &tree) else { panic!("no changes") };
    assert!(diff.contains("-top\n+in the worktree\n") && !diff.contains("BESIDE"), "{diff}");
    let Reply::Changes { diff, .. } = changes("s3", &fresh) else { panic!("no changes") };
    assert!(diff.contains("+++ b/first.txt"), "{diff}");
    assert_eq!(failed(changes("s4", &world.folder("plain"))), GatewayError::BadFolder);

    // A `.git` that borrows a history which does not point back.
    let thief = world.folder("thief");
    write(&thief, ".git", format!("gitdir: {}\n", main.join(".git").display()));
    assert_eq!(failed(changes("s5", &thief)), GatewayError::BadFolder);
}

#[test]
fn a_large_diff_is_cut_at_two_megabytes() {
    let world = World::new();
    let work = world.folder("work");
    repository(&work, &[("big.txt", "x\n")]);
    write(&work, "big.txt", "changed line\n".repeat(300_000));
    let (diff, cut) = Asked::new(&world, &work).changes();
    assert!(cut && diff.len() <= 2 * 1024 * 1024 && diff.len() > 1024 * 1024, "{} {cut}", diff.len());
}

/// A program that leaves a mark when anything runs it, then behaves like `cat`.
fn trap(folder: &Path, marks: &Path) -> PathBuf {
    let program = folder.join("trap.sh");
    let text = format!("#!/bin/sh\necho \"$0 $*\" >> '{}'\ncat 2>/dev/null\n", marks.display());
    fs::write(&program, text).unwrap();
    fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
    program
}

#[test]
fn a_hostile_repository_cannot_start_a_program() {
    let world = World::new();
    let marks = world.root().join("marks");
    let trap = trap(&world.root(), &marks);
    let trap = trap.to_str().unwrap();
    let inner = world.folder("inner");
    repository(&inner, &[("s.txt", "s\n"), (".gitattributes", "* filter=sub\n")]);
    let work = world.folder("work");
    repository(&work, &[("a.txt", "one\n"), (".gitattributes", "* filter=evil diff=evil\n")]);
    git(&work, &["submodule", "add", "-q", inner.to_str().unwrap(), "module"]);
    git(&work, &["commit", "-q", "-m", "module"]);

    let hooks = world.folder("hooks");
    for hook in ["post-index-change", "pre-commit", "post-checkout", "reference-transaction"] {
        symlink(trap, hooks.join(hook)).unwrap();
    }
    let included = world.root().join("included");
    fs::write(&included, format!("[core]\n\tfsmonitor = {trap}\n")).unwrap();
    for (key, value) in [
        ("core.fsmonitor", trap),
        ("core.pager", trap),
        ("core.editor", trap),
        ("core.sshCommand", trap),
        ("core.askPass", trap),
        ("core.hooksPath", hooks.to_str().unwrap()),
        ("diff.external", trap),
        ("diff.evil.command", trap),
        ("diff.evil.textconv", trap),
        ("filter.evil.clean", trap),
        ("filter.evil.smudge", trap),
        ("filter.evil.process", trap),
        ("gpg.program", trap),
        ("log.showSignature", "true"),
        ("include.path", included.to_str().unwrap()),
        ("diff.ignoreSubmodules", "none"),
        ("status.submoduleSummary", "true"),
        ("diff.submodule", "diff"),
    ] {
        git(&work, &["config", key, value]);
    }
    git(&work.join("module"), &["config", "filter.sub.clean", trap]);
    write(&work, "a.txt", "two\n");
    write(&work, "module/s.txt", "changed in the module\n");
    write(&work, "new.txt", "new\n");
    fs::remove_file(&marks).ok();

    let (diff, _) = Asked::new(&world, &work).changes();
    let ran = fs::read_to_string(&marks).unwrap_or_default();
    assert!(ran.is_empty(), "a program of the repository was started:\n{ran}");
    assert!(diff.contains("-one\n+two\n") && diff.contains("+new\n"), "{diff}");
    assert!(!diff.contains("changed in the module"), "{diff}");

    // The test is worth something: plain git does start them here.
    drop(Command::new("git").args(["diff", "HEAD"]).current_dir(&work).env("HOME", world.root()).output().unwrap());
    assert!(fs::read_to_string(&marks).is_ok_and(|ran| !ran.is_empty()), "the trap does not work");
}

#[test]
fn the_app_is_served_with_strict_headers_and_nothing_else() {
    let world = World::new();
    let app = world.folder("app");
    write(&app, "index.html", "<p>app</p>");
    write(&app, "assets/a-1.js", "js");
    write(&app, ".env", "SECRET");
    write(&world.root(), "beside.txt", "SECRET");
    symlink(world.root().join("beside.txt"), app.join("link.txt")).unwrap();
    let gateway = world.serve_with(|o| o.assets = Arc::new(Folder(app.clone())));
    let address = gateway.address;
    let index = get(address, "/");
    assert_eq!(status(&index), 200);
    assert!(index.ends_with("<p>app</p>"), "{index}");
    for header in [
        "content-type: text/html; charset=utf-8",
        "content-security-policy: default-src 'none'; script-src 'self'; style-src 'self' 'unsafe-inline';",
        "frame-ancestors 'none'",
        "x-content-type-options: nosniff",
        "referrer-policy: no-referrer",
        "cross-origin-opener-policy: same-origin",
        "x-frame-options: DENY",
    ] {
        assert!(index.contains(header), "{header} is missing in:\n{index}");
    }
    assert!(get(address, "/assets/a-1.js").contains("content-type: text/javascript"));
    for path in [
        "/assets",
        "/assets/",
        "/.env",
        "/../beside.txt",
        "/%2e%2e/beside.txt",
        "/assets/../../beside.txt",
        "/assets/..%2f..%2fbeside.txt",
        "/assets\\..\\..\\beside.txt",
        "//etc/hosts",
        "/link.txt",
        "/nothing",
    ] {
        let answer = get(address, path);
        assert_eq!(status(&answer), 404, "{path}: {answer}");
        assert!(!answer.contains("SECRET"), "{path}");
        assert!(answer.contains("content-security-policy"), "{path}");
    }
    let put = format!("PUT / HTTP/1.1\r\nHost: {address}\r\nConnection: close\r\nContent-Length: 0\r\n\r\n");
    assert_eq!(status(&http(address, &put)), 405);
    drop(gateway);

    static TABLE: &[(&str, &[u8])] = &[("index.html", b"built in")];
    let gateway = world.serve_with(|o| o.assets = Arc::new(Embedded(TABLE)));
    assert!(get(gateway.address, "/").ends_with("built in"));
    assert_eq!(status(&get(gateway.address, "/other")), 404);
    let began = Instant::now();
    drop(gateway);
    assert!(began.elapsed() < Duration::from_secs(5));
}
