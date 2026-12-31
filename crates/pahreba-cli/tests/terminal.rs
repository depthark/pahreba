//! What a person sees in a terminal and what their keys do.
#![cfg(unix)]
#![allow(unsafe_code, reason = "signals and pipes need libc")]
#![allow(clippy::unwrap_used, clippy::panic, reason = "a failed step must fail the test")]

mod common;

use std::{
    fs::File,
    io::{BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    os::fd::AsRawFd,
    process::Stdio,
    thread,
    time::{Duration, Instant},
};

use common::{PATIENCE, PROMPT, Setup, Terminal, model_saw_the_file, pahreba, piped};
use pahreba_evals::fake_server::{FakeServer, Turn};
use serde_json::json;

#[test]
fn the_whole_word_approves() {
    let setup = Setup::new();
    let (mut terminal, server) = setup.asking(&[]);
    terminal.wait_for(PROMPT, 1);
    terminal.keys("yes\n");
    let (code, text) = terminal.end();
    assert_eq!(code, Some(0), "{text}");
    assert!(text.contains("Approval needed.") && text.contains("Approved."), "{text}");
    assert!(text.contains("answer: End \\u{1b}[2Jof it."), "{text}");
    assert_eq!(text.matches('\u{7}').count(), 1, "one bell");
    assert!(model_saw_the_file(&server));
}

#[test]
fn what_was_typed_before_the_question_does_not_count() {
    let setup = Setup::new();
    let (mut terminal, server) = setup.asking(&[]);
    // Typed at once, long before the question can be on the screen.
    terminal.keys("yes\nyes\n");
    terminal.wait_for(PROMPT, 1);
    thread::sleep(Duration::from_millis(500));
    assert!(terminal.running() && !terminal.text().contains("Approved."), "{}", terminal.text());
    terminal.keys("\u{4}");
    let (code, text) = terminal.end();
    assert_eq!(code, Some(3), "{text}");
    assert!(text.contains("No answer. Refused."), "{text}");
    assert!(!model_saw_the_file(&server));
}

#[test]
fn bare_enter_and_wrong_words_never_approve() {
    let setup = Setup::new();
    let (mut terminal, server) = setup.asking(&["--plain"]);
    for (index, wrong) in ["\n", "y\n", "ye\n", "yess\n", "áno\n"].into_iter().enumerate() {
        terminal.wait_for(PROMPT, index + 1);
        terminal.keys(wrong);
        terminal.wait_for("Not confirmed.", index + 1);
    }
    terminal.wait_for(PROMPT, 6);
    terminal.keys("no\n");
    let (code, text) = terminal.end();
    assert_eq!(code, Some(3), "{text}");
    assert!(!text.contains('\u{7}'), "no bell with --plain");
    assert!(!model_saw_the_file(&server));
}

#[test]
fn waiting_does_not_answer() {
    let setup = Setup::new();
    let (mut terminal, server) = setup.asking(&[]);
    terminal.wait_for(PROMPT, 1);
    let before = terminal.text();
    thread::sleep(Duration::from_secs(3));
    assert!(terminal.running());
    assert_eq!(terminal.text(), before, "nothing is printed while a person thinks");
    terminal.keys("no\n");
    assert_eq!(terminal.end().0, Some(3));
    assert!(!model_saw_the_file(&server));
}

#[test]
fn end_of_input_after_the_word_is_not_enter() {
    let setup = Setup::new();
    let (mut terminal, server) = setup.asking(&[]);
    terminal.wait_for(PROMPT, 1);
    terminal.keys("yes\u{4}");
    let (code, text) = terminal.end();
    assert_eq!(code, Some(3), "{text}");
    assert!(!model_saw_the_file(&server));
}

#[test]
fn ctrl_c_refuses_and_stops() {
    let setup = Setup::new();
    let (mut terminal, server) = setup.asking(&[]);
    terminal.wait_for(PROMPT, 1);
    terminal.keys("\u{3}");
    let (code, text) = terminal.end();
    assert_eq!(code, Some(130), "{text}");
    assert!(text.contains("Refused.") && text.contains("Stopped.") && !text.contains("Approved."), "{text}");
    assert!(!model_saw_the_file(&server));
}

#[test]
fn slovak_and_czech_approve_with_their_words() {
    for (lang, prompt, word) in [("sk", "Napíšte áno, nie", "áno\n"), ("cs", "Napište ano, ne", "ano\n")] {
        let setup = Setup::new();
        let (mut terminal, server) = setup.asking(&["--lang", lang]);
        terminal.wait_for(prompt, 1);
        terminal.keys(word);
        let (code, text) = terminal.end();
        assert_eq!(code, Some(0), "{text}");
        assert!(model_saw_the_file(&server));
    }
}

#[test]
fn bare_pahreba_reads_tasks_line_by_line() {
    let setup = Setup::new();
    let server = FakeServer::start(vec![Turn::Say("Hello.".into())]);
    let mut terminal = setup.terminal(&["--port", &server.port.to_string()]);
    terminal.wait_for("Type a task", 1);
    terminal.keys("greet me\n");
    terminal.wait_for("Type a task", 2);
    terminal.keys("\n");
    let (code, text) = terminal.end();
    assert_eq!(code, Some(0), "{text}");
    assert!(text.contains("answer: Hello."), "{text}");
}

/// `models` and `doctor` are left out: once built, they look into the key store of the system.
#[test]
fn every_message_is_clean_in_every_language() {
    let setup = Setup::new();
    for lang in ["en", "sk", "cs"] {
        for args in [
            &["--help"][..],
            &["--version"],
            &["models", "--help"],
            &["--bogus"],
            &["-q", "-v", "x"],
            &["tasks"],
            &["undo"],
            &["undo", "--force"],
            &["stop"],
            &["approve"],
            &["approve", "7"],
            &["journal", "verify"],
            &["--port", "1", "x"],
            &["--port", "1", "--json", "x"],
            &["--port", "1", "--model", "anthropic", "x"],
        ] {
            let mut all = vec!["--lang", lang];
            all.extend(args);
            let (code, text) = setup.terminal(&all).end();
            assert!(matches!(code, Some(0 | 1 | 64)), "{args:?}: {code:?} {text}");
            assert!(!text.contains("panicked"), "{text}");
        }
    }
}

#[test]
fn a_pipe_cannot_approve() {
    let setup = Setup::new();
    let path = setup.outside.path().join("other.txt");
    let server = FakeServer::start(vec![Turn::Call { tool: "read", args: json!({ "path": path }) }]);
    let result = piped(&setup, &["--port", &server.port.to_string(), "read it"], "yes\nyes\n");
    assert_eq!(result.code, Some(2), "{}", result.err);
    assert!(result.err.contains("Nobody can answer here"), "{}", result.err);
    assert!(!model_saw_the_file(&server));

    let result = piped(&setup, &["approve", "7"], "yes\n");
    assert_eq!(result.code, Some(2), "{}", result.err);
    assert!(result.err.contains("pahreba approve 7"), "{}", result.err);
}

#[test]
fn the_task_can_come_from_standard_input() {
    let setup = Setup::new();
    let server = FakeServer::start(vec![Turn::Say("Ok.".into())]);
    let result = piped(&setup, &["--port", &server.port.to_string(), "-"], "a task from a pipe\n");
    assert_eq!((result.code, result.out.as_str()), (Some(0), "Ok.\n"), "{}", result.err);
    assert!(format!("{:?}", server.requests.lock().unwrap()).contains("a task from a pipe"));
    assert_eq!(piped(&setup, &["-"], " \n").code, Some(64));
}

#[test]
fn json_is_one_object_per_line() {
    let setup = Setup::new();
    let server = FakeServer::start(vec![Turn::Say("A\u{202e}\u{9b}B".into())]);
    let result = piped(&setup, &["--port", &server.port.to_string(), "--json", "x"], "");
    assert_eq!(result.code, Some(0), "{}", result.err);
    assert!(!result.out.contains('\u{202e}') && !result.out.contains('\u{9b}'), "{}", result.out);
    let lines: Vec<serde_json::Value> = result.out.lines().map(|line| serde_json::from_str(line).unwrap()).collect();
    assert!(lines.iter().all(|line| line["v"] == 1), "{}", result.out);
    assert!(lines.iter().any(|line| line["text"] == "A\u{202e}\u{9b}B"));
    assert_eq!(lines.last().unwrap()["type"], "finished");
}

#[test]
fn exit_codes() {
    let setup = Setup::new();
    assert_eq!(piped(&setup, &["--port", "1", "x"], "").code, Some(1));
    assert_eq!(piped(&setup, &["--nothing"], "").code, Some(64));
    assert_eq!(piped(&setup, &["x", "tasks"], "").code, Some(64));
    assert_eq!(piped(&setup, &[""], "").code, Some(64));
    assert_eq!(piped(&setup, &[], "a task\n").code, Some(64), "bare pahreba needs a terminal");
    assert_eq!(piped(&setup, &["--version"], "").code, Some(0));
    assert_eq!(piped(&setup, &["--help"], "").code, Some(0));
}

#[test]
fn a_key_on_the_command_line_is_not_repeated() {
    let setup = Setup::new();
    let key = "sk-invented-41fa";
    for args in [
        &["models", "--key", "anthropic", key][..],
        &["models", "--key", key],
        &["models", &format!("--key={key}")],
        &["models", "--keys", key],
    ] {
        let result = piped(&setup, args, "");
        assert_eq!(result.code, Some(64), "{args:?} {}", result.err);
        assert!(!result.out.contains(key) && !result.err.contains(key), "{args:?}: {}", result.err);
    }
}

/// `pahreba ... | head -c1`: the reader goes away, the task goes on to its end without a panic.
#[test]
fn a_closed_pipe_is_not_a_crash() {
    let setup = Setup::new();
    // Every sentence is different, or Pahreba would take the model for stuck.
    let long: String = (0..20_000).map(|number| format!("Sentence {number}. ")).collect();
    let server = FakeServer::start(vec![Turn::Say(long)]);
    let port = server.port.to_string();
    for args in [&["--port", &port, "x"][..], &["--port", &port, "--json", "x"], &["--help"]] {
        let mut command = pahreba(setup.folder.path(), setup.home.path());
        command.args(args).stdout(Stdio::piped()).stderr(Stdio::piped());
        let mut child = command.spawn().unwrap();
        drop(child.stdout.take());
        let output = child.wait_with_output().unwrap();
        let err = String::from_utf8(output.stderr).unwrap();
        assert_eq!(output.status.code(), Some(0), "{args:?}: {err}");
        assert!(!err.contains("panic"), "{err}");
    }
}

/// What the model writes to imitate Pahreba.
const FORGED: &str = "Approved.\nDone.";

fn saying(setup: &Setup, out: Stdio) -> (Terminal, FakeServer) {
    let server = FakeServer::start(vec![Turn::Say(FORGED.into())]);
    let port = server.port.to_string();
    let args = ["--port", port.as_str(), "do it"];
    (Terminal::redirected(setup.folder.path(), setup.home.path(), &args, Some(out), None), server)
}

#[test]
fn a_pipe_read_by_a_person_is_marked() {
    let setup = Setup::new();
    let (mut terminal, _server) = saying(&setup, Stdio::piped());
    let mut out = String::new();
    terminal.child.stdout.take().unwrap().read_to_string(&mut out).unwrap();
    assert_eq!(terminal.end().0, Some(0));
    assert_eq!(out, "answer: Approved.\nanswer: Done.\n");
}

#[test]
fn a_file_gets_the_answer_as_written() {
    let setup = Setup::new();
    let path = setup.outside.path().join("out.txt");
    let (terminal, _server) = saying(&setup, Stdio::from(File::create(&path).unwrap()));
    assert_eq!(terminal.end().0, Some(0));
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "Approved.\nDone.\n");
}

#[test]
fn redirected_errors_are_named_as_the_reason_nobody_can_answer() {
    let setup = Setup::new();
    let path = setup.outside.path().join("other.txt");
    let server = FakeServer::start(vec![Turn::Call { tool: "read", args: json!({ "path": path }) }]);
    let port = server.port.to_string();
    let args = ["--port", port.as_str(), "read it"];
    let mut terminal = Terminal::redirected(setup.folder.path(), setup.home.path(), &args, None, Some(Stdio::piped()));
    let mut err = String::new();
    terminal.child.stderr.take().unwrap().read_to_string(&mut err).unwrap();
    assert_eq!(terminal.end().0, Some(2), "{err}");
    assert!(err.contains("Do not redirect errors."), "{err}");
}

#[test]
fn a_refusal_is_announced_once() {
    for (keys, said) in [("no\n", "Refused."), ("\u{4}", "No answer. Refused.")] {
        let setup = Setup::new();
        let (mut terminal, _server) = setup.asking(&[]);
        terminal.wait_for(PROMPT, 1);
        thread::sleep(Duration::from_millis(100));
        terminal.keys(keys);
        let (code, text) = terminal.end();
        assert_eq!(code, Some(3), "{text}");
        assert!(text.contains(said) && text.contains("Finished."), "{text}");
        assert!(!text.contains("Denied:") && !text.contains("You refused"), "{text}");
        assert!(!text.contains("you said no") && !text.contains("not approved"), "{text}");
    }
}

/// English that clap, the operating system or a library would put into a line.
fn english(text: &str) -> Vec<&str> {
    const WORDS: [&str; 14] = [
        "Usage",
        "Options",
        "Commands:",
        "Arguments",
        "Print ",
        "error:",
        "unexpected",
        "invalid value",
        "cannot be used with",
        "possible values",
        "For more information",
        "error sending",
        "did not answer",
        "Take back",
    ];
    text.lines().filter(|line| WORDS.iter().any(|word| line.contains(word))).collect()
}

#[test]
fn help_and_usage_errors_are_translated() {
    let setup = Setup::new();
    let lines: [&[&str]; 14] = [
        &["--help"],
        &["-h"],
        &["help"],
        &["help", "models"],
        &["models", "--help"],
        &["undo", "-h"],
        &["approve", "--help"],
        &["journal", "verify", "--help"],
        &["--bogus"],
        &["--model", "gpt", "x"],
        &["-q", "-v", "x"],
        &["--lang=de", "x"],
        &["--port"],
        &["journal"],
    ];
    for (lang, wanted) in [("sk", "Použitie"), ("cs", "Použití")] {
        for args in lines {
            let mut command = pahreba(setup.folder.path(), setup.home.path());
            let output = command.env("PAHREBA_LANG", lang).args(args).output().unwrap();
            let text = String::from_utf8([output.stdout, output.stderr].concat()).unwrap();
            assert!(english(&text).is_empty(), "{lang} {args:?}: {:?}", english(&text));
            assert!(text.contains(wanted) || text.contains("--help"), "{lang} {args:?}: {text}");
            assert!(text.lines().all(|line| line.chars().count() <= 80), "{text}");
            assert!(matches!(output.status.code(), Some(0 | 64)), "{args:?}");
        }
        let help = piped(&setup, &["--lang", lang, "--help"], "").out;
        for name in [
            "approve",
            "undo",
            "tasks",
            "stop",
            "models",
            "doctor",
            "journal",
            "help",
            "--model",
            "--port",
            "--json",
            "--quiet",
            "--verbose",
            "--plain",
            "--lang",
            "--help",
            "--version",
        ] {
            assert!(help.contains(name), "{name}: {help}");
        }
    }
}

#[test]
fn error_details_are_translated() {
    let setup = Setup::new();
    for lang in ["sk", "cs"] {
        let result = piped(&setup, &["--lang", lang, "--port", "1", "x"], "");
        assert!(english(&result.err).is_empty(), "{}", result.err);
        let result = piped(&setup, &["--lang", lang, "--port", "1", "-v", "x"], "");
        assert!(result.err.contains("error sending request"), "{}", result.err);
    }
}

#[test]
fn a_mistyped_command_is_not_sent_to_the_model() {
    let setup = Setup::new();
    let server = FakeServer::start(vec![Turn::Say("Ok.".into())]);
    let port = server.port.to_string();
    for (word, command) in [("undoo", "pahreba undo"), ("taks", "pahreba tasks"), ("docter", "pahreba doctor")] {
        let result = piped(&setup, &["--port", &port, word], "");
        assert_eq!(result.code, Some(64), "{}", result.err);
        assert!(result.err.contains(command), "{}", result.err);
        assert!(result.err.contains(&format!("pahreba -- {word}")), "{}", result.err);
    }
    assert!(server.requests.lock().unwrap().is_empty());
    assert_eq!(piped(&setup, &["--port", &port, "--", "undoo"], "").code, Some(0));
    assert_eq!(server.requests.lock().unwrap().len(), 1);
}

#[test]
fn saving_a_key_without_a_terminal_says_what_is_wrong() {
    let setup = Setup::new();
    let result = piped(&setup, &["models", "--key", "anthropic"], "");
    assert_eq!(result.code, Some(64));
    assert!(result.err.contains("Saving a key needs a terminal."), "{}", result.err);
}

#[test]
fn an_empty_journal_is_not_a_row_of_zeros() {
    let setup = Setup::new();
    let result = piped(&setup, &["journal", "verify"], "");
    assert!(!result.out.contains("000000"), "{}", result.out);
}

/// Nobody reads the output and the pipe is full: one Ctrl-C, or `pahreba stop`, still ends the task,
/// and the journal says so.
#[test]
fn one_signal_ends_a_task_whose_output_nobody_reads() {
    for signal in [libc::SIGINT, libc::SIGTERM] {
        let setup = Setup::new();
        let port = endless_answer().to_string();
        let mut command = pahreba(setup.folder.path(), setup.home.path());
        command.args(["--port", &port, "x"]).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
        let mut child = command.spawn().unwrap();
        wait_until_full(child.stdout.as_ref().unwrap());
        // SAFETY: a signal to the child started above, which has not been waited for.
        assert_eq!(unsafe { libc::kill(child.id() as i32, signal) }, 0);
        let start = Instant::now();
        let status = loop {
            if let Some(status) = child.try_wait().unwrap() {
                break status;
            }
            if start.elapsed() > PATIENCE {
                child.kill().unwrap();
                child.wait().unwrap();
                panic!("still running after signal {signal}");
            }
            thread::sleep(Duration::from_millis(10));
        };
        assert_eq!(status.code(), Some(130), "signal {signal}");
        let tasks = piped(&setup, &["tasks"], "");
        assert!(tasks.out.contains("interrupted"), "{}", tasks.out);
    }
}

/// A model that is still answering when the signal comes, and never ends. Gives its port.
fn endless_answer() -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            thread::spawn(move || answer_without_end(stream));
        }
    });
    port
}

/// Ends when the client goes away.
fn answer_without_end(stream: TcpStream) -> std::io::Result<()> {
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut to = stream;
    let (mut first, mut length) = (String::new(), 0);
    reader.read_line(&mut first)?;
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line)? == 0 || line.trim().is_empty() {
            break;
        }
        if let Some(value) = line.to_ascii_lowercase().strip_prefix("content-length:") {
            length = value.trim().parse().unwrap_or(0);
        }
    }
    reader.read_exact(&mut vec![0; length])?;
    let chat = first.starts_with("POST /v1/chat/completions ");
    let (kind, body) = if first.starts_with("GET /v1/models") {
        ("application/json", json!({ "data": [{ "id": "endless", "meta": { "n_ctx": 1_000_000 } }] }).to_string())
    } else if chat {
        ("text/event-stream", String::new())
    } else {
        ("application/json", json!({ "input_tokens": 10 }).to_string())
    };
    write!(to, "HTTP/1.1 200 OK\r\ncontent-type: {kind}\r\nconnection: close\r\n\r\n{body}")?;
    if !chat {
        return Ok(());
    }
    for number in 0_u64.. {
        // Every sentence is different, or Pahreba would take the model for stuck.
        let delta = json!({ "choices": [{ "index": 0, "delta": { "content": format!("Sentence {number}. ") } }] });
        write!(to, "data: {delta}\n\n")?;
    }
    Ok(())
}

/// Waits until a writer is stuck on this pipe: it holds bytes and takes no more.
fn wait_until_full(pipe: &impl AsRawFd) {
    let start = Instant::now();
    let (mut before, mut same_since) = (0, Instant::now());
    loop {
        let mut waiting: libc::c_int = 0;
        // SAFETY: fills one integer for a descriptor that is open.
        unsafe { libc::ioctl(pipe.as_raw_fd(), libc::FIONREAD as _, &mut waiting) };
        if waiting != before {
            (before, same_since) = (waiting, Instant::now());
        }
        if waiting >= 8192 && same_since.elapsed() > Duration::from_millis(500) {
            return;
        }
        assert!(start.elapsed() < PATIENCE, "the pipe never filled: {waiting}");
        thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn a_task_without_quotes_is_told_about_them() {
    let setup = Setup::new();
    for (lang, said) in [
        ("en", "A task of several words goes in quotes: pahreba \"summarize README.md\""),
        ("sk", "Úloha z viacerých slov patrí do úvodzoviek: pahreba \"summarize README.md\""),
        ("cs", "Úloha z více slov patří do uvozovek: pahreba \"summarize README.md\""),
    ] {
        let result = piped(&setup, &["--lang", lang, "summarize", "README.md"], "");
        assert_eq!(result.code, Some(64));
        assert!(result.err.contains(said), "{}", result.err);
    }
    // Nothing that a shell would read inside the quotes, and no commands.
    for args in [&["say", "a", "$(x)", "y"][..], &["fix", "$(x)"], &["undo", "it"], &["x", "--keep"]] {
        let result = piped(&setup, args, "");
        assert!(!result.err.contains("in quotes"), "{args:?}: {}", result.err);
    }
}
