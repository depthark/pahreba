//! Real programs on a real PTY. Unix only: Windows is not verified.
#![cfg(unix)]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod common;

use std::{
    io::Write,
    process::Command,
    time::{Duration, Instant},
};

use common::{Fake, LIMIT, lives, number_after, shell, start, start_in};
use stayput_contracts::{Exit, SessionState, session::Input};
use stayput_terminal::{StatusRules, TerminalOptions, TextRange};

#[allow(clippy::print_stderr)]
fn report(line: std::fmt::Arguments) {
    let _ = writeln!(std::io::stderr(), "{line}");
}

#[test]
fn what_is_typed_comes_back_at_once() {
    let running = start(shell("stty -echo; echo ready; cat"));
    running.session.wait_for("ready");
    running.type_text("hello\n");
    running.session.wait_for("hello");
    let mut times: Vec<Duration> = (0..21)
        .map(|_| {
            std::thread::sleep(Duration::from_millis(30));
            let before = running.session.seen.lock().unwrap().bytes;
            let sent = Instant::now();
            running.type_text("x\n");
            running.session.wait("an echo", |seen| seen.bytes > before);
            sent.elapsed()
        })
        .collect();
    times.sort();
    report(format_args!("echo: median {:?}, slowest {:?}", times[10], times[20]));
    assert!(times[10] < Duration::from_millis(5), "median echo {:?}", times[10]);
}

#[test]
fn a_new_size_reaches_the_program() {
    let mut running = start(shell("stty size; read x; stty size"));
    running.session.wait_for("24 80");
    running.session.send(Input::Resize { cols: 100, rows: 30 });
    running.type_text("\n");
    running.session.wait_for("30 100");
    assert_eq!(running.finish(), Exit::Done);
}

#[test]
fn the_end_of_the_program_is_its_exit_and_nothing_is_lost() {
    let mut fine = start(shell("printf done"));
    assert_eq!(fine.finish(), Exit::Done);
    assert_eq!(fine.text(), "done\n");
    let mut bad = start(shell("printf 'last words'; exit 3"));
    assert_eq!(bad.finish(), Exit::Error);
    assert_eq!(bad.session.output(), "last words");
    let mut long = start(shell("i=0; while [ $i -lt 3000 ]; do i=$((i+1)); echo line $i; done; exit 1"));
    assert_eq!(long.finish(), Exit::Error);
    assert!(long.session.output().ends_with("line 3000\r\n"));
    assert_eq!(long.handle.text(TextRange::Last(1)), "line 3000\n");
}

#[test]
fn a_program_that_cannot_start_says_so() {
    let mut running =
        start(TerminalOptions { program: Some("/no/such\x1bprogram".into()), ..TerminalOptions::default() });
    assert_eq!(running.finish(), Exit::Error);
    let said = running.session.output();
    assert!(said.starts_with("stayput: cannot start the program:") && !said.contains('\x1b'), "{said:?}");
}

#[test]
fn the_shell_of_the_person_is_the_default() {
    let running = start(TerminalOptions::default());
    running.type_text("echo sum=$((40+2))\n");
    running.session.wait_for("sum=42");
}

#[test]
fn only_chosen_variables_reach_the_program() {
    let mut options = shell("env; echo end");
    options.env.push(("MINE".into(), "yes".into()));
    let mut running = start(options);
    running.finish();
    let env = running.session.output();
    for wanted in ["TERM=xterm-256color", "COLORTERM=truecolor", "STAYPUT_SESSION=s7", "MINE=yes", "OSC7577_TOKEN="] {
        assert!(env.contains(wanted), "{wanted} in {env}");
    }
    // Cargo sets these for the test itself; they stand for anything of the host.
    assert!(std::env::var_os("CARGO_PKG_NAME").is_some());
    assert!(!env.contains("CARGO_"), "{env}");
}

#[test]
fn diacritics_wide_characters_and_emoji_survive_split_writes() {
    // The two bytes of one letter and the four of an emoji arrive apart.
    let script = r"printf 'Zlty \305'; sleep 0.1; printf '\275lt\303\275 k\303\264\305\210 \346\227\245\346\234\254 \360\237'; sleep 0.1; printf '\221\251\342\200\215\360\237\222\273 e\314\201\n'";
    let mut running = start(shell(script));
    running.finish();
    let expected = "Zlty Žltý kôň 日本 👩\u{200d}💻 e\u{301}\n";
    assert_eq!(running.text(), expected);
    assert_eq!(running.session.output(), expected.replace('\n', "\r\n"));
}

#[test]
fn a_cursor_query_is_answered_to_the_program() {
    let mut running = start(shell(
        r"stty raw -echo; printf 'ab\033[6n'; reply=$(dd bs=1 count=6 2>/dev/null | od -An -c | tr -s ' '); stty sane; echo; echo got$reply",
    ));
    running.finish();
    assert!(running.text().contains("033 [ 1 ; 3 R"), "{}", running.text());
    assert!(!running.session.output().contains("[6n"));
}

#[test]
fn state_title_and_resume_come_from_the_program_and_ask_nothing() {
    let sum = if cfg!(target_os = "macos") { "shasum -a 256" } else { "sha256sum" };
    let script = format!(
        r#"printf '\033]0;my build\007\033]7501;state=blocked:kind=permission:msg=QWxsb3c/\007'; read x
body="pid=$$:time=$(date +%s):argv=dmlt,YS50eHQ"
mac=$(printf '%s:%s' "$body" "$OSC7577_TOKEN" | {sum} | cut -c1-64)
printf '\033]7577;%s:mac=%s\007' "$body" "$mac"
printf '\033]7501;state=working\007'; read x"#
    );
    let mut running = start(shell(&script));
    running.session.wait("blocked", |seen| seen.states.contains(&SessionState::Blocked) && !seen.titles.is_empty());
    running.type_text("\n");
    running.session.wait("working", |seen| seen.states.contains(&SessionState::Working));
    let until = Instant::now() + LIMIT;
    while running.session.info.lock().unwrap().resume.is_none() {
        assert!(Instant::now() < until, "no resume command");
        std::thread::sleep(Duration::from_millis(5));
    }
    {
        let info = running.session.info.lock().unwrap();
        assert_eq!(info.resume, Some(vec!["vim".to_owned(), "a.txt".to_owned()]));
        assert_eq!(info.title.as_deref(), Some("my build"));
        assert_eq!(info.state, SessionState::Working);
    }
    assert_eq!(running.session.seen.lock().unwrap().titles, ["my build"]);
    running.type_text("\n");
    assert_eq!(running.finish(), Exit::Done);
    assert_eq!(running.session.info.lock().unwrap().resume, None, "it ended by itself");
    assert_eq!(running.session.asked.load(std::sync::atomic::Ordering::SeqCst), 0);
}

#[test]
fn status_changes_are_not_a_flood() {
    let script = r"i=0; while [ $i -lt 2000 ]; do i=$((i+1)); printf '\033]7501;state=working\007\033]7501;state=idle\007\033]0;%s\007' $i; done";
    let started = Instant::now();
    let mut running = start(shell(script));
    running.finish();
    let seen = running.session.seen.lock().unwrap();
    let allowed = usize::try_from(started.elapsed().as_millis() / 100).unwrap() + 3;
    assert!(seen.titles.len() <= allowed, "{} titles, {allowed} allowed", seen.titles.len());
    assert!(seen.states.len() <= allowed);
    assert_eq!(seen.titles.last().map(String::as_str), Some("2000"));
}

#[test]
fn rules_can_turn_the_reports_off() {
    let mut options = shell(r"printf '\033]0;t\007\033]7501;state=working\007'; echo x");
    options.status_rules = StatusRules { program_status: false, titles: false, ..StatusRules::default() };
    let mut running = start(options);
    running.finish();
    let seen = running.session.seen.lock().unwrap();
    assert!(seen.titles.is_empty() && !seen.states.contains(&SessionState::Working));
}

// Ending.

#[test]
fn a_program_and_its_jobs_that_ignore_hangup_are_killed() {
    // `set -m` gives the job a process group of its own, as an interactive shell does.
    let script = "trap '' HUP; set -m; sleep 300 & echo job=$!; echo shell=$$.; wait";
    let mut running = start(shell(script));
    running.session.wait_for("shell=");
    running.session.wait("the number", |seen| seen.output.ends_with(b".\r\n"));
    let output = running.session.output();
    let pids = [number_after(&output, "job"), number_after(&output, "shell")];
    assert!(pids.iter().all(|&pid| lives(pid)));
    let stopped = Instant::now();
    running.session.stop();
    assert_eq!(running.finish(), Exit::Interrupted);
    assert!(stopped.elapsed() >= Duration::from_secs(2), "hangup gets its time first: {:?}", stopped.elapsed());
    assert!(stopped.elapsed() < Duration::from_secs(5), "{:?}", stopped.elapsed());
    for pid in pids {
        assert!(!lives(pid), "process {pid} survived");
    }
}

#[test]
fn a_hangup_is_enough_for_a_program_that_listens() {
    let script = "trap 'echo bye; exit 0' HUP; echo ready; while :; do sleep 0.05; done";
    let mut running = start(shell(script));
    running.session.wait_for("ready");
    let stopped = Instant::now();
    running.session.stop();
    assert_eq!(running.finish(), Exit::Interrupted);
    assert!(stopped.elapsed() < Duration::from_millis(1500), "{:?}", stopped.elapsed());
}

#[test]
fn jobs_left_behind_end_with_the_program() {
    let mut running = start(shell("trap '' HUP; sleep 300 & echo job=$!."));
    assert_eq!(running.finish(), Exit::Done);
    let job = number_after(&running.session.output(), "job");
    assert!(!lives(job), "process {job} survived");
}

#[test]
fn a_stuck_session_does_not_keep_processes_alive() {
    let running = start(shell("trap '' HUP; echo shell=$$.; while :; do echo x; sleep 0.05; done"));
    running.session.wait_for("x\r\n");
    let pid = number_after(&running.session.output(), "shell");
    running.session.stuck.store(true, std::sync::atomic::Ordering::SeqCst);
    std::thread::sleep(Duration::from_millis(100));
    running.session.stop();
    let until = Instant::now() + Duration::from_secs(6);
    while lives(pid) {
        assert!(Instant::now() < until, "the program lives while emit hangs");
        std::thread::sleep(Duration::from_millis(50));
    }
}

// Screen.

/// Draws `bytes` in a second terminal and returns it once it has read them all.
fn redrawn(bytes: &[u8]) -> common::Running {
    let file = tempfile::NamedTempFile::new().unwrap();
    std::fs::write(file.path(), bytes).unwrap();
    let mut copy = start(shell(&format!("stty -opost -echo; cat '{}'", file.path().display())));
    copy.finish();
    copy
}

fn assert_same_when_redrawn(running: &common::Running) {
    let bytes = running.screen_bytes();
    let copy = redrawn(&bytes);
    assert_eq!(copy.text(), running.text());
    assert_eq!(String::from_utf8_lossy(&copy.screen_bytes()), String::from_utf8_lossy(&bytes));
}

fn has(program: &str) -> bool {
    Command::new("sh").args(["-c", &format!("command -v {program}")]).output().is_ok_and(|o| o.status.success())
}

fn full_screen_program(script: &str, on_screen: &str, quit: &str) {
    let mut running =
        start(shell(&format!("i=0; while [ $i -lt 40 ]; do i=$((i+1)); echo before $i; done; {script}; echo after")));
    let until = Instant::now() + LIMIT;
    // The lines before it may hold the same text, so its own screen has to be there too.
    let own_screen = || String::from_utf8_lossy(&running.screen_bytes()).contains("\x1b[?1049h");
    while !own_screen() || !running.handle.text(TextRange::Screen).contains(on_screen) {
        assert!(Instant::now() < until, "{on_screen:?} not in {:?}", running.handle.text(TextRange::Screen));
        std::thread::sleep(Duration::from_millis(10));
    }
    // Let the program finish drawing: wait until no output arrives for a moment.
    let mut bytes = 0;
    while bytes != running.session.seen.lock().unwrap().bytes {
        bytes = running.session.seen.lock().unwrap().bytes;
        std::thread::sleep(Duration::from_millis(300));
    }
    assert!(own_screen());
    assert_same_when_redrawn(&running);
    running.type_text(quit);
    assert_eq!(running.finish(), Exit::Done);
    assert!(running.text().ends_with("before 40\nafter\n"), "{:?}", running.text());
}

#[test]
fn vim_is_drawn_again_and_leaves_the_shell() {
    if has("vim") {
        full_screen_program("printf 'first line\\nžltá\\n' > f; vim -u NONE -i NONE -N f", "first line", ":q!\r");
    }
}

#[test]
fn less_is_drawn_again_and_leaves_the_shell() {
    if has("less") {
        full_screen_program("seq 200 > f; less f", "20", "q");
    }
}

#[test]
fn output_of_real_programs_is_drawn_again_the_same() {
    let script = "ls -lG /usr/bin | head -200; man ls 2>/dev/null | head -100; git --version; printf '\\033[1;38;5;99mcolour\\033[0m\\t|\\n'";
    let mut options = shell(script);
    options.env.push(("MANPAGER".into(), "cat".into()));
    let mut running = start(options);
    running.finish();
    assert!(running.text().lines().count() > 100);
    assert_same_when_redrawn(&running);
}

#[test]
fn a_client_that_joins_during_output_misses_nothing() {
    let script = "i=0; while [ $i -lt 4000 ]; do i=$((i+1)); echo line $i; done";
    let session = Fake::new();
    let running = start_in(std::sync::Arc::clone(&session), shell(script));
    session.wait_for("line 50\r\n");
    // As the host does: under the lock that `emit` takes, note where the client starts.
    let (screen, from) = {
        let seen = session.seen.lock().unwrap();
        (running.screen_bytes(), seen.output.len())
    };
    session.wait_for("line 4000\r\n");
    let mut joined = screen;
    joined.extend_from_slice(&session.seen.lock().unwrap().output[from..]);
    let copy = redrawn(&joined);
    assert_eq!(copy.text(), running.text());
}
