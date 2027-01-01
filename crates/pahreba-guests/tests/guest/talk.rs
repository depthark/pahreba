//! The conversation: mapping, questions, stopping and everything an agent can do wrong.

use std::{process::Command, time::Duration};

use pahreba_contracts::{
    Answer, Exit, SessionEvent, SessionKind, SessionState,
    session::{GuestStep, Question, When},
};
use pahreba_guests::{AgentEntry, Guest, GuestError, GuestOptions};

use super::{
    Test,
    rig::{Running, Temp, entry, options},
};

pub const TESTS: &[Test] = &[
    ("text_thought_plan_title_model", text_thought_plan_title_model),
    ("nothing_is_announced_and_nothing_inherited", nothing_is_announced_and_nothing_inherited),
    ("tool_calls", tool_calls),
    ("permission_once_only", permission_once_only),
    ("no_always_and_no_hidden_command", no_always_and_no_hidden_command),
    ("question_keeps_the_command", question_keeps_the_command),
    ("late_answer_reaches_no_other_request", late_answer_reaches_no_other_request),
    ("message_now_cancels", message_now_cancels),
    ("message_later_waits", message_later_waits),
    ("agent_that_ignores_cancel", agent_that_ignores_cancel),
    ("message_while_a_question_is_open", message_while_a_question_is_open),
    ("stop_kills_the_whole_group", stop_kills_the_whole_group),
    ("stop_cancels_an_open_question", stop_cancels_an_open_question),
    ("crash", crash),
    ("endless_line", endless_line),
    ("too_long_line_and_nonsense", too_long_line_and_nonsense),
    ("flood_is_limited", flood_is_limited),
    ("foreign_text_is_clean", foreign_text_is_clean),
    ("unknown_request_gets_an_error", unknown_request_gets_an_error),
    ("errors_of_the_agent", errors_of_the_agent),
    ("failures_at_the_start", failures_at_the_start),
    ("resume", resume),
    ("new_refuses", new_refuses),
];

fn text_thought_plan_title_model() {
    let run = Running::start(&[], |options| {
        options.first_message = Some("hello".into());
        options.resume_command = vec!["pahreba".into(), "again".into()];
    });
    run.session.wait_idle(1);
    let events = run.session.events();
    // It is not idle before the first message, or the person would be asked for one.
    assert!(
        events.iter().rposition(|e| matches!(e, SessionEvent::Said { .. }))
            < events.iter().position(|e| matches!(e, SessionEvent::State { state: SessionState::Idle }))
    );
    let has = |wanted: &dyn Fn(&SessionEvent) -> bool| events.iter().any(wanted);
    assert!(has(&|e| matches!(e, SessionEvent::Said { text, .. } if text == "hello")));
    assert!(has(&|e| matches!(e, SessionEvent::GuestText { text, thought: true } if text == "hmm")));
    assert!(has(&|e| matches!(e, SessionEvent::Title { title } if title == "Greeting second")));
    assert_eq!(run.session.text(), "hiPlan:\n- [completed] look\n");
    let info = run.session.info.lock().unwrap().clone();
    assert_eq!(info.kind, SessionKind::Guest { agent: "fake".into(), sandboxed: false });
    assert_eq!((info.model.as_deref(), info.title.as_deref()), (Some("fake-2"), Some("Greeting second")));
    assert_eq!(info.resume.unwrap(), ["pahreba", "again", "sess-1"]);
    assert_eq!(info.state, SessionState::Idle);
    let (exit, session) = run.stop();
    assert_eq!(exit, Exit::Interrupted);
    assert_eq!(session.info.lock().unwrap().state, SessionState::Done);
    assert_eq!(session.reports(), "");
}

fn nothing_is_announced_and_nothing_inherited() {
    let run = Running::new();
    run.session.say("caps");
    run.session.wait_idle(2);
    let said = run.session.text();
    assert!(said.contains(r#""clientCapabilities":{}"#), "{said}");
    // `HOME` of this process is not passed on.
    assert!(said.contains(r#"env=["PATH"]"#), "{said}");
}

fn tool_calls() {
    let run = Running::new();
    run.session.say("tool");
    run.session.wait_idle(2);
    let tools: Vec<_> = run
        .session
        .events()
        .into_iter()
        .filter_map(|event| match event {
            SessionEvent::GuestTool { id, title, step, output } => Some((id, title, step, output)),
            _ => None,
        })
        .collect();
    let of = |id: &str, title: &str, step, output: Option<&str>| {
        (id.to_owned(), title.to_owned(), step, output.map(str::to_owned))
    };
    assert_eq!(
        tools,
        [
            of("c1", "Edit a.rs", GuestStep::Started, None),
            of("c1", "Edit a.rs", GuestStep::Done, Some("diff of /w/a.rs:\nfn a() {}")),
            of("c2", "Never ends", GuestStep::Started, None),
            of("c2", "Never ends", GuestStep::Failed, None),
        ]
    );
}

fn permission_once_only() {
    for (answer, chosen) in [
        (Answer::Approved, "chose allow-once"),
        (Answer::Refused, "chose reject-once"),
        (Answer::Unavailable, "chose cancelled"),
    ] {
        let run = Running::new();
        run.session.say("permission");
        run.session.wait_question(1);
        assert_eq!(run.session.info.lock().unwrap().state, SessionState::Blocked);
        let Question::Guest { title, detail } = run.session.questions().remove(0) else { panic!("not a guest") };
        assert_eq!(title, "Run tests");
        // The command is there, and the escape in it cannot hide anything.
        assert!(detail.starts_with("kind: execute\ninput: {\"command\":\"cargo test\\u001b[2K\"}"), "{detail}");
        run.session.answer(answer);
        run.session.wait_text(chosen);
        run.session.wait_idle(2);
    }
}

fn no_always_and_no_hidden_command() {
    for (prompt, why) in [("always-only", "only once"), ("long-command", "too long")] {
        let run = Running::new();
        run.session.say(prompt);
        run.session.wait_idle(2);
        assert!(run.session.questions().is_empty(), "{prompt}");
        assert!(run.session.reports().contains(why), "{}", run.session.reports());
        let said = run.session.text();
        assert!(said == "chose cancelled" || said == "chose reject-once", "{said}");
    }
}

fn question_keeps_the_command() {
    let run = Running::new();
    run.session.say("parts");
    run.session.wait_question(1);
    let Question::Guest { detail, .. } = run.session.questions().remove(0) else { panic!("not a guest") };
    // What the request itself brings does not push out what was said about the call before.
    assert_eq!(detail, "kind: execute\nfile: /w/build\ninput: {\"command\":\"rm -r build\"}\n");
}

fn late_answer_reaches_no_other_request() {
    let run = Running::new();
    run.session.say("leave");
    run.session.wait_question(1);
    run.session.wait_idle(2);
    run.session.say("permission");
    run.session.wait_said("permission");
    // The yes belongs to the request of the first turn, which is over.
    run.session.answer(Answer::Approved);
    run.session.wait_question(2);
    run.session.answer(Answer::Refused);
    run.session.wait_text("chose reject-once");
    assert!(!run.session.text().contains("allow"), "{}", run.session.text());
}

fn message_now_cancels() {
    let run = Running::new();
    run.session.say("slow");
    run.session.wait_text("working");
    run.session.say("echo now");
    run.session.wait_text("echo now");
    run.session.wait_idle(2);
}

fn message_later_waits() {
    let run = Running::new();
    run.session.say("deaf");
    run.session.wait_text("working");
    run.session.input("echo later", When::Later);
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(run.session.text(), "working", "Later must not cancel");
    // A message that is meant for now goes first, and both wait until the agent is done.
    run.session.say("echo now");
    run.session.wait_text("echo later");
    assert_eq!(run.session.text(), "workingfinished anywayecho nowecho later");
}

fn agent_that_ignores_cancel() {
    let run = Running::new();
    run.session.say("deaf");
    run.session.wait_text("working");
    run.session.say("echo one");
    run.session.wait_text("finished anywayecho one");
    run.session.say("hang");
    run.session.wait_text("pids");
    let (exit, _) = run.stop();
    assert_eq!(exit, Exit::Interrupted);
}

fn message_while_a_question_is_open() {
    let run = Running::new();
    run.session.say("permission");
    run.session.wait_question(1);
    run.session.say("echo after");
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(run.session.text(), "", "nothing is cancelled while the person decides");
    run.session.answer(Answer::Approved);
    run.session.wait_text("echo after");
}

fn alive(pid: &str) -> bool {
    let out = Command::new("/bin/ps").args(["-o", "stat=", "-p", pid]).output().unwrap();
    let state = String::from_utf8_lossy(&out.stdout).trim().to_owned();
    !state.is_empty() && !state.starts_with('Z')
}

fn stop_kills_the_whole_group() {
    let run = Running::new();
    run.session.say("hang");
    run.session.wait_text("pids ");
    let pids: Vec<String> = run.session.text().split(' ').skip(1).map(str::to_owned).collect();
    assert!(pids.len() == 2 && pids.iter().all(|pid| alive(pid)), "{pids:?}");
    let (exit, _) = run.stop();
    assert_eq!(exit, Exit::Interrupted);
    let deadline = std::time::Instant::now() + super::rig::LIMIT;
    while pids.iter().any(|pid| alive(pid)) {
        assert!(std::time::Instant::now() < deadline, "still alive: {pids:?}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn stop_cancels_an_open_question() {
    let run = Running::new();
    run.session.say("permission");
    run.session.wait_question(1);
    let (exit, session) = run.stop();
    assert_eq!(exit, Exit::Interrupted);
    assert!(!session.text().contains("allow"));
}

fn crash() {
    let run = Running::new();
    run.session.say("crash");
    let (exit, session) = run.exit();
    assert_eq!(exit, Exit::Error);
    assert!(session.reports().contains("ended by itself"), "{}", session.reports());
    assert_eq!(session.info.lock().unwrap().state, SessionState::Error);
}

fn endless_line() {
    let run = Running::new();
    run.session.say("endless");
    let (exit, _) = run.exit();
    assert_eq!(exit, Exit::Error);
}

fn too_long_line_and_nonsense() {
    let run = Running::new();
    run.session.say("too-long");
    run.session.wait_idle(2);
    assert!(run.session.reports().contains("too long"), "{}", run.session.reports());
    run.session.say("garbage");
    run.session.wait_idle(3);
    assert_eq!(run.session.text(), "after the long linestill here");
}

fn flood_is_limited() {
    let run = Running::new();
    run.session.say("flood");
    run.session.wait_idle(2);
    let events = run.session.events();
    let tools = events.iter().filter(|e| matches!(e, SessionEvent::GuestTool { step: GuestStep::Started, .. })).count();
    assert_eq!(tools, 500);
    assert!(events.len() < 21_100, "{}", events.len());
    assert!(run.session.text().contains("sent too much"));
}

fn foreign_text_is_clean() {
    let run = Running::new();
    run.session.say("control");
    run.session.wait_idle(2);
    assert_eq!(run.session.text(), "red\\u{1b}[31m\\u{d}\\u{202e}end");
    run.session.say("error");
    run.session.wait_idle(3);
    assert!(run.session.reports().contains("boom\\u{1b}[0m"), "{}", run.session.reports());
}

fn unknown_request_gets_an_error() {
    let run = Running::new();
    run.session.say("unknown");
    run.session.wait_idle(2);
    assert_eq!(run.session.text(), r#"answer "r1" -32601"#);
}

fn errors_of_the_agent() {
    let run = Running::new();
    run.session.say("error");
    run.session.wait_idle(2);
    assert!(run.session.reports().contains("answered with an error"));
    run.session.say("echo still alive");
    run.session.wait_text("still alive");
}

fn failures_at_the_start() {
    for (flag, why) in [("version2", "another version"), ("auth", "not logged in")] {
        let (exit, session) = Running::start(&[flag], |_| {}).exit();
        assert_eq!(exit, Exit::Error, "{flag}");
        assert!(session.reports().contains(why), "{flag}: {}", session.reports());
    }
    let run = Running::start(&["mute"], |options| options.timings.start = Duration::from_millis(200));
    let (exit, session) = run.exit();
    assert_eq!(exit, Exit::Error);
    assert!(session.reports().contains("in time"), "{}", session.reports());
}

fn resume() {
    for (flag, method) in [("resume", "session/resume"), ("load", "session/load")] {
        let run = Running::start(&[flag], |options| options.resume = Some("old-7".into()));
        run.session.wait_text(method);
        run.session.say("echo on");
        run.session.wait_text("echo on");
        // The replay of `session/load` is in the history already.
        assert!(!run.session.text().contains("replayed"), "{}", run.session.text());
    }
    let run = Running::start(&[], |options| options.resume = Some("old-7".into()));
    let (exit, session) = run.exit();
    assert_eq!(exit, Exit::Error);
    assert!(session.reports().contains("cannot go on"));
}

fn new_refuses() {
    let folder = Temp::new();
    let base = || options(entry(&[]), &folder.0);
    let refused = |change: &dyn Fn(&mut GuestOptions)| {
        let mut options = base();
        change(&mut options);
        Guest::new(options).err()
    };
    assert_eq!(refused(&|_| {}), None);
    // A sandbox was asked for: never run without one.
    assert_eq!(refused(&|o| o.sandbox = true), Some(GuestError::NoSandbox));
    assert!(GuestOptions::new(entry(&[]), folder.0.clone(), Vec::new()).sandbox);
    assert_eq!(refused(&|o| o.resume = Some("--yolo".into())), Some(GuestError::BadResume));
    assert_eq!(refused(&|o| o.folder = folder.0.join("none")), Some(GuestError::BadFolder));
    let missing = AgentEntry { name: "x".into(), program: "no-such-agent".into(), ..AgentEntry::default() };
    let expected = Some(GuestError::NotInstalled("no-such-agent".into()));
    assert_eq!(refused(&|o| o.agent = missing.clone()), expected);
    let own = folder.0.join("agent");
    std::fs::copy("/bin/sh", &own).unwrap();
    let inside = AgentEntry { program: own.to_string_lossy().into_owned(), ..missing.clone() };
    assert!(matches!(refused(&|o| o.agent = inside.clone()), Some(GuestError::BadAgent(_))));
}
