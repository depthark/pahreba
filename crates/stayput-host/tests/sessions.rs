//! Real processes: this test binary is also the session process and the client that gets killed
//! (see `role`).
#![allow(clippy::unwrap_used, clippy::panic, clippy::expect_used, reason = "a failed step must fail the test")]
#![allow(clippy::print_stdout, reason = "the measurement is printed")]
#![allow(unsafe_code, reason = "the tests look at descriptors and limits of their own processes")]
#![cfg(unix)]

use std::{
    io::{BufRead, BufReader, Write},
    os::{fd::AsRawFd, unix::net::UnixStream},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

use stayput_contracts::{
    Answer, Body, Exit, Session, SessionEvent, SessionInfo, SessionKind, SessionState,
    session::{FromSession, GuestStep, Input, PROTOCOL, Question, Refusal, ToSession, When},
};
use stayput_host::{
    Connection, Error, Options, connect, find, list, remove, serve, serve_again, start, start_again, watch,
};

const LIMIT: Duration = Duration::from_secs(20);

// ---------------------------------------------------------------- the other processes

struct TestBody(String);

fn tool(session: &Arc<dyn Session>, title: String, output: Option<String>) {
    session.emit(SessionEvent::GuestTool { id: "t".into(), title, step: GuestStep::Done, output });
}

fn question() -> Question {
    Question::Guest { title: "may I".into(), detail: "d".into() }
}

impl Body for TestBody {
    fn screen(&self) -> Option<Box<dyn Fn() -> SessionEvent + Send + Sync>> {
        (self.0 == "screen").then(|| {
            let draw = || SessionEvent::Screen { cols: 80, rows: 24, data: "c2NyZWVu".into() };
            Box::new(draw) as Box<dyn Fn() -> SessionEvent + Send + Sync>
        })
    }

    fn run(self: Box<Self>, session: Arc<dyn Session>) -> Exit {
        session.update(&mut |info| info.title = Some(std::process::id().to_string()));
        session.emit(SessionEvent::State { state: SessionState::Idle });
        let born = Instant::now();
        let mut ticks = 0_u64;
        // A session that a broken test forgot ends by itself.
        while born.elapsed() < Duration::from_secs(90) {
            if session.stopping() {
                return Exit::Interrupted;
            }
            let input = session.next(Duration::from_millis(if self.0 == "tick" { 10 } else { 500 }));
            let text = match input {
                Some(Input::Say { text, .. }) => {
                    // As a real body does when it hands the message to its agent.
                    session.emit(SessionEvent::Said { text: text.clone(), tag: None });
                    text
                }
                Some(Input::Type(keys)) => {
                    session.emit(SessionEvent::Output { data: String::from_utf8_lossy(&keys).into_owned() });
                    continue;
                }
                Some(Input::Resize { cols, rows }) => format!("resize {cols} {rows}"),
                None => {
                    if self.0 == "tick" {
                        ticks += 1;
                        tool(&session, format!("tick {ticks}"), None);
                    }
                    continue;
                }
            };
            let (word, rest) = text.split_once(' ').unwrap_or((&text, ""));
            let count: usize = rest.parse().unwrap_or(0);
            match word {
                "done" => return Exit::Done,
                "ask" => {
                    let answer = session.ask(question());
                    tool(&session, format!("answer {answer:?}"), None);
                }
                "paced" => {
                    for n in 0..count {
                        tool(&session, format!("n {n}"), None);
                        if n % 20 == 0 {
                            thread::sleep(Duration::from_millis(1));
                        }
                    }
                    tool(&session, "end".into(), None);
                }
                "flood" => {
                    for n in 0..count {
                        tool(&session, format!("n {n}"), Some("x".repeat(4096)));
                    }
                    tool(&session, "end".into(), None);
                }
                "chunks" => {
                    for _ in 0..count {
                        session.emit(SessionEvent::GuestText { text: "a".into(), thought: false });
                    }
                    tool(&session, "end".into(), None);
                }
                // Is a descriptor of the starter still open here?
                "fd" => {
                    // SAFETY: F_GETFD only reads; a closed number gives an error.
                    let open = unsafe { libc::fcntl(count as i32, libc::F_GETFD) } != -1;
                    // SAFETY: no pointers.
                    let own = unsafe { libc::getsid(0) } == unsafe { libc::getpid() };
                    tool(&session, format!("fd open={open} own-session={own}"), None);
                }
                _ => tool(&session, text.clone(), None),
            }
        }
        Exit::Error
    }
}

fn env(name: &str) -> String {
    std::env::var(name).unwrap_or_default()
}

/// Not a test: what this binary does when a test starts it.
#[test]
fn role() {
    match env("STAYPUT_TEST_ROLE").as_str() {
        "session" => {
            if env("STAYPUT_TEST_BODY") == "small-disk" {
                // SAFETY: plain calls; a write beyond the limit then fails with an error.
                unsafe {
                    libc::signal(libc::SIGXFSZ, libc::SIG_IGN);
                    let limit = libc::rlimit { rlim_cur: 64 * 1024, rlim_max: 64 * 1024 };
                    libc::setrlimit(libc::RLIMIT_FSIZE, &raw const limit);
                }
            }
            let options = Options {
                sessions: env("STAYPUT_TEST_FOLDER").into(),
                id: env("STAYPUT_TEST_ID"),
                name: env("STAYPUT_TEST_NAME"),
                kind: SessionKind::Task,
                folder: "/w".into(),
                branch: None,
                model: None,
                task: None,
                resume: None,
            };
            let body = Box::new(TestBody(env("STAYPUT_TEST_BODY")));
            if env("STAYPUT_TEST_AGAIN").is_empty() {
                serve(options, body)
            } else {
                serve_again(options, body)
            };
        }
        "client" => {
            let mut connection =
                connect(Path::new(&env("STAYPUT_TEST_FOLDER")), &env("STAYPUT_TEST_ID"), None).unwrap();
            let mut seen = 0;
            while connection.recv().unwrap().is_some() {
                seen += 1;
                if seen == 20 {
                    std::fs::write(env("STAYPUT_TEST_MARK"), "reading").unwrap();
                }
            }
        }
        "knock" => {
            let code = match UnixStream::connect(env("STAYPUT_TEST_SOCKET")) {
                Ok(_) => 10,
                Err(error) if error.kind() == std::io::ErrorKind::PermissionDenied => 11,
                Err(_) => 12,
            };
            std::process::exit(code);
        }
        _ => {}
    }
}

fn me(role: &str) -> Command {
    let mut command = Command::new(std::env::current_exe().unwrap());
    command.args(["--exact", "role", "--nocapture"]).env("STAYPUT_TEST_ROLE", role);
    command
}

// ---------------------------------------------------------------- helpers

/// The sessions of one test. Whatever still runs at the end is killed.
struct World {
    _temp: tempfile::TempDir,
    folder: PathBuf,
}

impl World {
    fn new() -> Self {
        Self::deep("")
    }

    fn deep(below: &str) -> Self {
        let temp = tempfile::tempdir().unwrap();
        let folder = temp.path().join(below).join("sessions");
        Self { _temp: temp, folder }
    }

    fn command(&self, id: &str, name: &str, body: &str) -> Command {
        let mut command = me("session");
        command
            .env("HOME", self.folder.parent().unwrap())
            .env("STAYPUT_TEST_FOLDER", &self.folder)
            .env("STAYPUT_TEST_ID", id)
            .env("STAYPUT_TEST_NAME", name)
            .env("STAYPUT_TEST_BODY", body);
        command
    }

    /// Starts a session and waits until its body runs.
    fn session(&self, id: &str, body: &str) -> SessionInfo {
        self.named(id, id, body)
    }

    fn named(&self, id: &str, name: &str, body: &str) -> SessionInfo {
        start(&self.folder, id, self.command(id, name, body), LIMIT).unwrap();
        wait_for("the body", || self.info(id).filter(|i| i.title.is_some() && i.state != SessionState::Working))
    }

    fn info(&self, id: &str) -> Option<SessionInfo> {
        list(&self.folder).unwrap().into_iter().find(|s| s.id == id)
    }

    fn pid(&self, id: &str) -> i32 {
        self.info(id).unwrap().title.unwrap().parse().unwrap()
    }

    fn history(&self, id: &str) -> Vec<(u64, SessionEvent)> {
        let text = std::fs::read_to_string(self.folder.join(id).join("events.jsonl")).unwrap_or_default();
        text.split_inclusive('\n')
            .filter(|line| line.ends_with('\n'))
            .map(|line| match serde_json::from_str(line).unwrap() {
                FromSession::Event { seq: Some(seq), event, .. } => (seq, *event),
                other => panic!("not a saved event: {other:?}"),
            })
            .collect()
    }

    fn titles(&self, id: &str) -> Vec<String> {
        self.history(id).into_iter().filter_map(|(_, event)| title_of(&event)).collect()
    }
}

impl Drop for World {
    fn drop(&mut self) {
        for info in list(&self.folder).unwrap_or_default() {
            if info.state.is_live()
                && let Some(pid) = info.title.and_then(|t| t.parse::<i32>().ok())
            {
                signal(pid, libc::SIGKILL);
                wait_for("the end of a session", || (!alive(pid)).then_some(()));
            }
            // A killed session cannot take its socket out of /tmp itself.
            let socket = socket_of(self, &info.id);
            if socket.starts_with("/tmp") {
                drop(std::fs::remove_file(socket));
            }
        }
    }
}

fn signal(pid: i32, signal: i32) {
    // SAFETY: plain call with a process id of a child of this test.
    unsafe { libc::kill(pid, signal) };
}

fn alive(pid: i32) -> bool {
    // SAFETY: signal 0 only asks.
    unsafe { libc::kill(pid, 0) == 0 }
}

fn wait_for<T>(what: &str, mut ready: impl FnMut() -> Option<T>) -> T {
    let deadline = Instant::now() + LIMIT;
    loop {
        if let Some(value) = ready() {
            return value;
        }
        assert!(Instant::now() < deadline, "waited too long for {what}");
        thread::sleep(Duration::from_millis(10));
    }
}

fn title_of(event: &SessionEvent) -> Option<String> {
    match event {
        SessionEvent::GuestTool { title, .. } => Some(title.clone()),
        _ => None,
    }
}

fn say(connection: &Connection, text: &str) {
    connection.sender().send(&ToSession::Say { text: text.into(), when: When::Now, tag: None }).unwrap();
}

/// Reads events until one is wanted; a hang fails through the session's own time limit.
fn until<T>(connection: &mut Connection, mut wanted: impl FnMut(Option<u64>, &SessionEvent) -> Option<T>) -> T {
    loop {
        match connection.recv().unwrap() {
            Some(FromSession::Event { seq, event, .. }) => {
                if let Some(value) = wanted(seq, &event) {
                    return value;
                }
            }
            Some(FromSession::Current) => {}
            other => panic!("unexpected {other:?}"),
        }
    }
}

fn refusal(connection: &mut Connection) -> Refusal {
    loop {
        match connection.recv().unwrap() {
            Some(FromSession::Refused { why }) => return why,
            Some(_) => {}
            None => panic!("the end instead of a refusal"),
        }
    }
}

fn open_question(connection: &mut Connection) -> u64 {
    until(connection, |_, event| match event {
        SessionEvent::Ask { ask, .. } => Some(*ask),
        _ => None,
    })
}

fn tool_title(connection: &mut Connection, start: &str) -> String {
    until(connection, |_, event| title_of(event).filter(|t| t.starts_with(start)))
}

fn answer(connection: &Connection, ask: u64, answer: Answer) {
    connection.sender().send(&ToSession::Answer { ask, answer }).unwrap();
}

/// The socket of a session, wherever it was put.
fn socket_of(world: &World, id: &str) -> PathBuf {
    let dir = world.folder.join(id);
    std::fs::read_to_string(dir.join("socket")).map_or_else(|_| dir.join("s"), PathBuf::from)
}

// ---------------------------------------------------------------- tests

#[test]
fn work_goes_on_after_the_client_is_killed() {
    let world = World::new();
    world.session("s1", "tick");
    let mark = world.folder.join("mark");
    let mut client = me("client")
        .env("STAYPUT_TEST_FOLDER", &world.folder)
        .env("STAYPUT_TEST_ID", "s1")
        .env("STAYPUT_TEST_MARK", &mark)
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    wait_for("the client to read", || mark.exists().then_some(()));
    client.kill().unwrap();
    client.wait().unwrap();
    let then = world.titles("s1").len();
    wait_for("more work", || (world.titles("s1").len() > then + 20).then_some(()));
    assert!(world.info("s1").unwrap().state.is_live());
}

#[test]
fn two_clients_see_the_same_events() {
    let world = World::new();
    world.session("s1", "");
    let mut one = connect(&world.folder, "s1", None).unwrap();
    let mut two = connect(&world.folder, "s1", None).unwrap();
    say(&one, "paced 100");
    let read = |connection: &mut Connection| {
        let mut seen = Vec::new();
        until(connection, |seq, event| {
            seen.push((seq, serde_json::to_string(event).unwrap()));
            title_of(event).filter(|t| t == "end")
        });
        seen
    };
    let first = read(&mut one);
    assert_eq!(first, read(&mut two));
    assert_eq!(first[0].0, Some(1));
    // Once: the body says it, the host does not say it again.
    assert_eq!(first.iter().filter(|(_, e)| e.contains(r#""type":"said","text":"paced 100""#)).count(), 1);
}

#[test]
fn coming_back_leaves_no_gap_and_no_duplicate_under_load() {
    let world = World::new();
    world.session("s1", "");
    say(&connect(&world.folder, "s1", None).unwrap(), "paced 4000");
    let mut last = 0;
    let mut visits = 0;
    let mut ended = false;
    while !ended {
        let mut connection = connect(&world.folder, "s1", Some(last)).unwrap();
        visits += 1;
        for _ in 0..300 {
            ended = until(&mut connection, |seq, event| {
                assert_eq!(seq, Some(last + 1), "visit {visits}");
                last += 1;
                Some(title_of(event).is_some_and(|t| t == "end"))
            });
            if ended {
                break;
            }
        }
    }
    assert!(visits > 5, "{visits}");
    assert_eq!(last, world.history("s1").last().unwrap().0);
}

#[test]
fn a_killed_session_is_lost_and_its_history_is_whole() {
    let world = World::new();
    world.session("s1", "tick");
    wait_for("some work", || (world.titles("s1").len() > 30).then_some(()));
    let pid = world.pid("s1");
    signal(pid, libc::SIGKILL);
    wait_for("lost", || (world.info("s1")?.state == SessionState::Lost).then_some(()));
    let saved = world.history("s1");
    assert!(saved.iter().enumerate().all(|(i, (seq, _))| *seq == i as u64 + 1));
    let mut log = std::fs::OpenOptions::new().append(true).open(world.folder.join("s1/events.jsonl")).unwrap();
    log.write_all(br#"{"type":"event","seq":99999,"at_"#).unwrap();

    let mut connection = connect(&world.folder, "s1", Some(2)).unwrap();
    assert_eq!(connection.info.state, SessionState::Lost);
    let mut seqs = Vec::new();
    while let Some(FromSession::Event { seq, .. }) = connection.recv().unwrap() {
        seqs.push(seq.unwrap());
    }
    assert_eq!(seqs, (3..=saved.len() as u64).collect::<Vec<_>>());
    assert!(matches!(connection.sender().send(&ToSession::Stop), Err(Error::NotRunning)));
    remove(&world.folder, "s1").unwrap();
    assert!(world.info("s1").is_none());
}

#[test]
fn a_session_that_died_goes_on_with_its_history() {
    let world = World::new();
    let first = world.session("s1", "ask");
    let mut before = connect(&world.folder, "s1", None).unwrap();
    say(&before, "ask");
    let asked = open_question(&mut before);
    let again = || {
        let mut command = world.command("s1", "another name", "say");
        command.env("STAYPUT_TEST_AGAIN", "yes");
        start_again(&world.folder, "s1", command, LIMIT)
    };
    assert!(matches!(again(), Err(Error::StillRunning)));

    signal(world.pid("s1"), libc::SIGKILL);
    wait_for("lost", || (world.info("s1")?.state == SessionState::Lost).then_some(()));
    let log = world.folder.join("s1/events.jsonl");
    let old = world.history("s1").len() as u64;
    // The process died in the middle of a line.
    std::fs::OpenOptions::new().append(true).open(&log).unwrap().write_all(br#"{"type":"ev"#).unwrap();

    let info = again().unwrap();
    assert_eq!((info.id.as_str(), info.name.as_str()), ("s1", "s1"));
    assert_eq!(info.started_ms, first.started_ms);
    let mut connection = connect(&world.folder, "s1", None).unwrap();
    say(&connection, "hello again");
    tool_title(&mut connection, "hello again");
    let events = world.history("s1");
    assert!(events.iter().enumerate().all(|(i, (seq, _))| *seq == i as u64 + 1), "numbers go on");
    // Nobody can answer the question of the process that died.
    let next = &events.iter().find(|(seq, _)| *seq == old + 1).unwrap().1;
    assert!(matches!(next, SessionEvent::Answered { ask, answer: Answer::Unavailable } if *ask == asked), "{next:?}");
    answer(&connection, asked, Answer::Approved);
    assert_eq!(refusal(&mut connection), Refusal::NotOpen);
}

/// Its last state is written before its process is gone: a client that does not hang up holds it for a
/// while. Whoever goes on at once must not be refused.
#[test]
fn a_session_goes_on_at_once_after_it_ended() {
    let world = World::new();
    world.session("s1", "say");
    let lazy = connect(&world.folder, "s1", None).unwrap();
    lazy.sender().send(&ToSession::Stop).unwrap();
    wait_for("the end", || world.info("s1").filter(|info| !info.state.is_live()));
    let mut command = world.command("s1", "s1", "say");
    command.env("STAYPUT_TEST_AGAIN", "yes");
    let info = start_again(&world.folder, "s1", command, LIMIT).unwrap();
    assert!(info.state.is_live());
    drop(lazy);
}

#[test]
fn one_of_two_answers_wins_and_old_or_early_answers_do_not_count() {
    let world = World::new();
    world.session("s1", "");
    let mut one = connect(&world.folder, "s1", None).unwrap();
    let mut two = connect(&world.folder, "s1", None).unwrap();
    // Before there is a question, whatever number is guessed.
    answer(&one, 1, Answer::Approved);
    assert_eq!(refusal(&mut one), Refusal::NotOpen);

    say(&one, "ask");
    let ask = open_question(&mut one);
    assert_eq!(open_question(&mut two), ask);
    assert_eq!(world.info("s1").unwrap().state, SessionState::Blocked);
    // A client cannot say that nobody can answer.
    answer(&one, ask, Answer::Unavailable);
    assert_eq!(refusal(&mut one), Refusal::BadMessage);

    let (a, b) = (one.sender(), two.sender());
    let racing = |sender: stayput_host::Sender, answer| {
        thread::spawn(move || sender.send(&ToSession::Answer { ask, answer }).unwrap())
    };
    let threads = [racing(a, Answer::Approved), racing(b, Answer::Refused)];
    for thread in threads {
        thread.join().unwrap();
    }
    // Exactly one of the two is told that it came too late.
    let mut late = Vec::new();
    let mut seen = String::new();
    for (connection, mark) in [(&mut one, "mark-one"), (&mut two, "mark-two")] {
        say(connection, mark);
        loop {
            match connection.recv().unwrap() {
                Some(FromSession::Refused { why }) => late.push(why),
                Some(FromSession::Event { event, .. }) => match title_of(&event) {
                    Some(title) if title == mark => break,
                    Some(title) if title.starts_with("answer") => seen = title,
                    _ => {}
                },
                other => panic!("unexpected {other:?}"),
            }
        }
    }
    assert_eq!(late, [Refusal::NotOpen]);
    wait_for("the end of the question", || (world.info("s1")?.state == SessionState::Idle).then_some(()));
    let answered: Vec<Answer> = world
        .history("s1")
        .into_iter()
        .filter_map(|(_, e)| match e {
            SessionEvent::Answered { answer, .. } => Some(answer),
            _ => None,
        })
        .collect();
    assert_eq!(answered.len(), 1);
    assert_eq!(seen, format!("answer {:?}", answered[0]));

    say(&one, "ask");
    let next = open_question(&mut one);
    assert_ne!(next, ask);
    answer(&one, ask, Answer::Approved);
    assert_eq!(refusal(&mut one), Refusal::NotOpen);
    assert_eq!(world.info("s1").unwrap().state, SessionState::Blocked);
}

#[test]
fn stop_ends_a_question_with_unavailable() {
    let world = World::new();
    world.session("s1", "");
    let mut connection = connect(&world.folder, "s1", None).unwrap();
    say(&connection, "ask");
    open_question(&mut connection);
    connection.sender().send(&ToSession::Stop).unwrap();
    assert_eq!(tool_title(&mut connection, "answer"), "answer Unavailable");
    let exit = until(&mut connection, |_, e| match e {
        SessionEvent::Ended { exit } => Some(*exit),
        _ => None,
    });
    assert_eq!(exit, Exit::Interrupted);
    assert!(connection.recv().unwrap().is_none());
    let info = world.info("s1").unwrap();
    assert_eq!((info.state, info.exit), (SessionState::Done, Some(Exit::Interrupted)));
    remove(&world.folder, "s1").unwrap();
}

#[test]
fn finishing_unblocks_a_waiting_client_and_loses_nothing() {
    let world = World::new();
    world.session("s1", "");
    for round in 0..50 {
        let mut connection = connect(&world.folder, "s1", None).unwrap();
        let sender = connection.sender();
        let reading = thread::spawn(move || while connection.recv().unwrap().is_some() {});
        sender.send(&ToSession::Say { text: format!("kept {round}"), when: When::Now, tag: None }).unwrap();
        sender.finish();
        wait_for("the reader to come back", || reading.is_finished().then_some(()));
        reading.join().unwrap();
    }
    wait_for("every message", || (world.titles("s1").len() == 50).then_some(()));
    assert!(world.info("s1").unwrap().state.is_live());
}

#[test]
fn a_client_that_does_not_read_does_not_slow_the_work() {
    let world = World::new();
    world.session("s1", "");
    let mut silent = connect(&world.folder, "s1", None).unwrap();
    let began = Instant::now();
    // 16 MiB: far more than the queue of one client and the buffer of its socket.
    say(&connect(&world.folder, "s1", None).unwrap(), "flood 4000");
    wait_for("the work", || {
        let text = std::fs::read(world.folder.join("s1/events.jsonl")).unwrap();
        text[text.len().saturating_sub(300)..].windows(5).any(|w| w == b"\"end\"").then_some(())
    });
    println!("4000 events of 4 KiB with a silent client: {:?}", began.elapsed());
    assert!(began.elapsed() < Duration::from_secs(10));
    let mut events = 0;
    loop {
        match silent.recv().unwrap() {
            Some(FromSession::Refused { why }) => {
                assert_eq!(why, Refusal::TooSlow);
                break;
            }
            Some(_) => events += 1,
            None => break,
        }
    }
    assert!(events < 4000, "{events}");
}

#[test]
fn the_socket_and_the_files_are_for_us_only() {
    use std::os::unix::fs::PermissionsExt;
    let world = World::new();
    world.session("s1", "");
    let mode = |path: &Path| std::fs::metadata(path).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(&world.folder), 0o700);
    assert_eq!(mode(&world.folder.join("s1")), 0o700);
    for file in ["info.json", "events.jsonl", "lock", "early.log"] {
        assert_eq!(mode(&world.folder.join("s1").join(file)), 0o600, "{file}");
    }
    assert_eq!(mode(&socket_of(&world, "s1")), 0o600);
}

#[test]
fn a_long_home_path_works() {
    let world = World::deep(&"a-very-long-folder-name/".repeat(8));
    world.session("s1", "");
    let socket = socket_of(&world, "s1");
    assert!(socket.starts_with("/tmp"), "{socket:?}");
    let mut connection = connect(&world.folder, "s1", None).unwrap();
    say(&connection, "hello");
    assert_eq!(tool_title(&mut connection, "hello"), "hello");

    // A cleaner of /tmp takes the socket away; the session puts it back.
    std::fs::remove_file(&socket).unwrap();
    wait_for("the socket", || socket.exists().then_some(()));
    say(&connect(&world.folder, "s1", None).unwrap(), "done");
    wait_for("the end", || (world.info("s1")?.state == SessionState::Done).then_some(()));
    wait_for("the socket to go", || (!socket.exists()).then_some(()));
}

/// Sends raw lines and returns what comes back until the end.
fn raw(world: &World, lines: &[&[u8]]) -> Vec<String> {
    let mut stream = UnixStream::connect(socket_of(world, "s1")).unwrap();
    stream.set_read_timeout(Some(LIMIT)).unwrap();
    for line in lines {
        // The session may close first, for example after a line that is too long.
        if stream.write_all(line).is_err() {
            break;
        }
    }
    stream.shutdown(std::net::Shutdown::Write).ok();
    BufReader::new(stream).lines().map_while(Result::ok).collect()
}

#[test]
fn bad_input_is_refused_and_nothing_breaks() {
    let world = World::new();
    world.session("s1", "");
    let refused = |why: &str| format!(r#"{{"type":"refused","why":"{why}"}}"#);
    assert_eq!(raw(&world, &[b"not json\n"]), [refused("bad_message")]);
    assert_eq!(raw(&world, &[b"{\"type\":\"stop\"}\n"]), [refused("bad_message")]);
    let other = format!("{{\"type\":\"hello\",\"v\":{},\"after\":null}}\n", PROTOCOL + 1);
    assert_eq!(raw(&world, &[other.as_bytes()]), [refused("other_version")]);
    let huge = vec![b'['; stayput_host::MAX_CLIENT_LINE + 2];
    assert_eq!(raw(&world, &[&huge]), [refused("bad_message")]);
    assert!(world.info("s1").unwrap().state.is_live(), "a stop without hello must not count");

    let mut connection = connect(&world.folder, "s1", None).unwrap();
    let sender = connection.sender();
    sender.send(&ToSession::Type { data: "***".into() }).unwrap();
    assert_eq!(refusal(&mut connection), Refusal::BadMessage);
    sender.send(&ToSession::Hello { v: PROTOCOL, after: None }).unwrap();
    assert_eq!(refusal(&mut connection), Refusal::BadMessage);
    say(&connection, "still here");
    assert_eq!(tool_title(&mut connection, "still"), "still here");

    // Too many at once.
    let more: Vec<_> = (0..stayput_host::MAX_CLIENTS + 3).map(|_| connect(&world.folder, "s1", None)).collect();
    assert!(more.iter().any(|c| matches!(c, Err(Error::Refused(_) | Error::Io { .. } | Error::NotRunning))));
    drop(more);
    wait_for("a free place", || connect(&world.folder, "s1", None).ok().map(drop));
}

#[test]
fn small_pieces_of_text_are_merged() {
    let world = World::new();
    world.session("s1", "");
    let mut connection = connect(&world.folder, "s1", None).unwrap();
    say(&connection, "chunks 2000");
    tool_title(&mut connection, "end");
    let pieces: Vec<String> = world
        .history("s1")
        .into_iter()
        .filter_map(|(_, e)| match e {
            SessionEvent::GuestText { text, .. } => Some(text),
            _ => None,
        })
        .collect();
    assert_eq!(pieces.concat(), "a".repeat(2000));
    assert!(pieces.len() < 20, "{}", pieces.len());
}

#[test]
fn a_terminal_gets_its_screen_once_and_output_is_not_saved() {
    let world = World::new();
    world.session("s1", "screen");
    let mut connection = connect(&world.folder, "s1", None).unwrap();
    until(&mut connection, |seq, e| matches!(e, SessionEvent::Screen { .. }).then(|| assert_eq!(seq, None)));
    connection.sender().send(&ToSession::Type { data: "aGk=".into() }).unwrap();
    until(&mut connection, |seq, e| match e {
        SessionEvent::Output { data } => Some((assert_eq!(seq, None), assert_eq!(data, "hi"))),
        SessionEvent::Screen { .. } => panic!("a second screen"),
        _ => None,
    });
    assert!(!std::fs::read_to_string(world.folder.join("s1/events.jsonl")).unwrap().contains("output"));
}

#[test]
fn names_are_unique_and_clean_and_sessions_are_found() {
    let world = World::new();
    let mut watcher = watch(&world.folder);
    assert_eq!(watcher.next(Duration::ZERO).unwrap(), Some(Vec::new()));
    assert_eq!(watcher.next(Duration::ZERO).unwrap(), None);
    assert_eq!(world.named("ab1", "fix tests", "").name, "fix tests");
    assert_eq!(watcher.next(LIMIT).unwrap().unwrap().len(), 1);
    assert_eq!(world.named("ab2", "fix\u{1b} tests", "").name, "fix tests 2");
    assert_eq!(world.named("cd3", &"x".repeat(100), "").name, "x".repeat(60));

    assert_eq!(find(&world.folder, "fix tests 2").unwrap().id, "ab2");
    assert_eq!(find(&world.folder, "cd").unwrap().id, "cd3");
    assert!(matches!(find(&world.folder, "ab"), Err(Error::Ambiguous(_))));
    assert!(matches!(find(&world.folder, "zz"), Err(Error::NoSession(_))));
    assert!(matches!(remove(&world.folder, "ab1"), Err(Error::StillRunning)));
    assert!(matches!(remove(&world.folder, ".."), Err(Error::BadId)));
    assert!(matches!(start(&world.folder, "ab1", me("none"), LIMIT), Err(Error::Exists(_))));

    let connection = connect(&world.folder, "ab2", None).unwrap();
    connection.sender().send(&ToSession::Rename { name: "fix tests\n".into() }).unwrap();
    connection.sender().send(&ToSession::Rename { name: "other".into() }).unwrap();
    wait_for("the new name", || (world.info("ab2")?.name == "other").then_some(()));
    let renamed: Vec<_> = world
        .history("ab2")
        .into_iter()
        .filter_map(|(_, e)| match e {
            SessionEvent::Renamed { name } => Some(name),
            _ => None,
        })
        .collect();
    assert_eq!(renamed, ["fix tests 2", "other"]);
}

#[test]
fn a_session_that_cannot_start_says_why() {
    let world = World::new();
    let mut command = Command::new("/bin/sh");
    command.args(["-c", "echo the model is missing >&2; exit 3"]);
    let error = start(&world.folder, "s1", command, LIMIT).unwrap_err().to_string();
    assert!(error.contains("the model is missing") && error.contains("exit status: 3"), "{error}");
    let mut silent = Command::new("/bin/sleep");
    silent.arg("30");
    let began = Instant::now();
    let error = start(&world.folder, "s2", silent, Duration::from_millis(500)).unwrap_err().to_string();
    assert!(error.contains("did not answer"), "{error}");
    assert!(began.elapsed() < Duration::from_secs(10));
    assert!(list(&world.folder).unwrap().is_empty());
    assert!(!world.folder.join("s2").exists());
}

#[test]
fn closing_the_terminal_does_not_end_it_and_it_inherits_nothing() {
    let world = World::new();
    let file = std::fs::File::open("/dev/null").unwrap();
    // SAFETY: duplicates an open descriptor to a free number above 100, without close-on-exec.
    let leaked = unsafe { libc::fcntl(file.as_raw_fd(), libc::F_DUPFD, 100) };
    assert!(leaked >= 100);
    world.session("s1", "");
    // SAFETY: the descriptor made above.
    unsafe { libc::close(leaked) };
    let pid = world.pid("s1");
    signal(pid, libc::SIGHUP);
    let mut connection = connect(&world.folder, "s1", None).unwrap();
    say(&connection, &format!("fd {leaked}"));
    assert_eq!(tool_title(&mut connection, "fd"), "fd open=false own-session=true");
}

#[test]
fn work_stops_when_the_history_cannot_be_written() {
    let world = World::new();
    world.session("s1", "small-disk");
    let mut connection = connect(&world.folder, "s1", None).unwrap();
    say(&connection, "flood 100");
    let why = until(&mut connection, |_, e| match e {
        SessionEvent::Task { event: stayput_contracts::UiEvent::Error { message, .. } } => Some(message.clone()),
        _ => None,
    });
    assert!(why.contains("cannot be written"), "{why}");
    wait_for("the end", || (world.info("s1")?.state == SessionState::Error).then_some(()));
    assert!(world.titles("s1").len() < 30);
}

#[test]
fn fifty_idle_sessions() {
    let world = World::new();
    for n in 0..50 {
        world.session(&format!("s{n}"), "");
    }
    let pids: Vec<String> = (0..50).map(|n| world.pid(&format!("s{n}")).to_string()).collect();
    let output = Command::new("ps").args(["-o", "rss=", "-p", &pids.join(",")]).output().unwrap();
    let sizes: Vec<u64> =
        String::from_utf8_lossy(&output.stdout).split_whitespace().filter_map(|s| s.parse().ok()).collect();
    assert_eq!(sizes.len(), 50);
    let total: u64 = sizes.iter().sum();
    println!("50 idle sessions: {} MiB resident in total, {} KiB each (debug test binary)", total / 1024, total / 50);
    assert!(total < 1024 * 1024, "decision 0013: under 1 GB");
}

/// Everything an ordinary shell needs, and no network. Connecting to a Unix socket is network.
#[cfg(target_os = "macos")]
#[test]
fn a_sandboxed_command_cannot_reach_a_session() {
    const NO_NETWORK: &str = "(version 1)(deny default)(allow process*)(allow signal)(allow sysctl-read)\
        (allow mach-lookup)(allow ipc-posix*)(allow file*)";
    let short = World::new();
    let long = World::deep(&"a-very-long-folder-name/".repeat(8));
    for world in [&short, &long] {
        world.session("s1", "");
        let socket = socket_of(world, "s1");
        let knock = |profile: &str| {
            let status = Command::new("/usr/bin/sandbox-exec")
                .args(["-p", profile])
                .arg(std::env::current_exe().unwrap())
                .args(["--exact", "role", "--nocapture"])
                .env("STAYPUT_TEST_ROLE", "knock")
                .env("STAYPUT_TEST_SOCKET", &socket)
                .stdout(Stdio::null())
                .status()
                .unwrap();
            status.code()
        };
        assert_eq!(knock(&format!("{NO_NETWORK}(allow network*)")), Some(10), "the control must connect");
        assert_eq!(knock(NO_NETWORK), Some(11), "{socket:?}");
    }
}
