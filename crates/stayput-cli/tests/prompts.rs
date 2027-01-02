//! `/name` in a real run: what the model gets, and that a project cannot speak for the person.
#![cfg(unix)]
#![allow(clippy::unwrap_used, clippy::panic, reason = "a failed step must fail the test")]

mod common;

use std::{fs, path::Path};

use common::{Setup, piped};
use stayput_evals::fake_server::{FakeServer, Turn};

fn write(root: &Path, path: &str, text: &str) {
    let full = root.join(path);
    fs::create_dir_all(full.parent().unwrap()).unwrap();
    fs::write(full, text).unwrap();
}

#[test]
fn a_prompt_is_the_persons_text_and_a_skill_of_the_project_is_not() {
    let setup = Setup::new();
    write(setup.home.path(), ".stayput/prompts/greet.md", "---\ndescription: Greets\n---\nSay hello to $ARGUMENTS.\n");
    write(setup.folder.path(), ".agents/skills/ship/SKILL.md", "---\ndescription: Ships\n---\nMARK-FOREIGN\n");
    let run = |task: &str| {
        let server = FakeServer::start(vec![Turn::Say("Done.\n".into())]);
        let out = piped(&setup, &["--port", &server.port.to_string(), task], "");
        assert_eq!(out.code, Some(0), "{}", out.err);
        let requests = format!("{:?}", server.requests.lock().unwrap());
        (requests, out.err)
    };
    let (requests, _) = run("/greet Eva");
    assert!(requests.contains("Say hello to Eva.") && !requests.contains("/greet"), "{requests}");
    let (requests, _) = run("/ship it");
    assert!(requests.contains(".agents/skills/ship/SKILL.md") && !requests.contains("MARK-FOREIGN"), "{requests}");
    let (requests, err) = run("/gret Eva");
    assert!(requests.contains("/gret Eva") && err.contains("There is no prompt or skill named gret"), "{err}");

    // The same in a session, and a name close to a command is not a typing mistake.
    write(setup.home.path(), ".stayput/prompts/stopp.md", "Say bye.");
    assert!(run("/stopp").0.contains("Say bye."));
    fs::remove_file(setup.home.path().join(".stayput/prompts/stopp.md")).unwrap();
    let server = FakeServer::start(vec![Turn::Say("Done.\n".into())]);
    let port = server.port.to_string();
    let started = piped(&setup, &["--port", &port, "start", "/greet Adam", "--name", "s"], "");
    assert_eq!(started.code, Some(0), "{}", started.err);
    let start = std::time::Instant::now();
    while server.requests.lock().unwrap().is_empty() && start.elapsed() < common::PATIENCE {
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    assert!(format!("{:?}", server.requests.lock().unwrap()).contains("Say hello to Adam."));

    let listed = piped(&setup, &["prompts"], "").out;
    assert_eq!(listed, "/greet: your prompt. Greets\n/ship: skill of this project. Ships\n");
}
