//! The socket: entering, rights, sessions, and who is kept out.
#![allow(clippy::unwrap_used, clippy::panic, clippy::expect_used, reason = "a failed step must fail the test")]
#![allow(clippy::print_stdout, reason = "measurements are printed")]
#![allow(unsafe_code, reason = "the tests end processes of their own")]
#![cfg(unix)]

#[allow(dead_code, reason = "each test binary uses a part")]
mod support;

use std::{
    net::{SocketAddr, TcpStream},
    process::Command,
    thread,
    time::{Duration, Instant},
};

use pahreba_contracts::{
    Answer, SessionEvent, SessionState,
    gateway::{FromGateway, GATEWAY, GatewayError, Query, Reply, Right, ToGateway},
    session::{FromSession, Refusal, ToSession},
};
use pahreba_gateway::Devices;
use support::*;
use tungstenite::Message;

#[test]
fn role() {
    support::role();
}

#[test]
fn from_enter_to_a_streamed_session_and_an_answered_question() {
    let world = World::new();
    let work = world.folder("work");
    world.session("s1", &work);
    let gateway = world.serve();
    let mut client = Client::open(gateway.address);
    client.send(&ToGateway::Enter { v: GATEWAY, token: world.window_token() });
    let Some(FromGateway::Welcome { right, computer, .. }) = client.next() else { panic!("no welcome") };
    assert_eq!((right, computer.as_str()), (Right::Approve, "test computer"));
    let Some(FromGateway::Sessions { sessions }) = client.next() else { panic!("no list") };
    assert_eq!(sessions.iter().map(|s| s.id.as_str()).collect::<Vec<_>>(), ["s1"]);

    client.attach("s1", None);
    assert_eq!(client.event("s1").0, Some(1));
    // Where the saved part ends.
    client.until(|m| matches!(m, FromGateway::From { message: FromSession::Current, .. }).then_some(()));
    client.say("s1", "hello");
    assert_eq!(client.tool("s1", "hello"), "hello");
    client.say("s1", "ask");
    let ask = client.question("s1");
    client.answer("s1", ask, Answer::Approved);
    assert_eq!(client.tool("s1", "answer"), "answer Approved");
    client.answer("s1", ask, Answer::Approved);
    assert_eq!(client.refused("s1"), Refusal::NotOpen);

    // Stopped showing it: the work goes on and nothing more comes.
    client.send(&ToGateway::Detach { session: "s1".into() });
    // Sending does not require showing, and shows nothing.
    client.say("s1", "unshown");
    wait_for("the message", || world.saved("s1").contains("unshown").then_some(()));
    assert!(world.info("s1").unwrap().state.is_live());

    // A new session appears in the list by itself.
    let Reply::Started { session } = client.start("go", &work, "s2") else { panic!("not started") };
    assert_eq!(session, "s2");
    let other = world.folder("other");
    world.session("s3", &other);
    client.until(|m| match m {
        FromGateway::Sessions { sessions } => (sessions.len() == 3).then_some(()),
        _ => None,
    });
    let Reply::Folders { folders } = client.ask(Query::Folders) else { panic!("no folders") };
    assert_eq!(folders, [other.to_str().unwrap(), work.to_str().unwrap()]);

    let Reply::Failed { code, detail } = client.start("fail", &work, "s4") else { panic!("started") };
    assert_eq!((code, detail.as_str()), (GatewayError::Failed, "no model"));
    for folder in [world.root().join("absent"), "relative".into(), world.gateway.clone(), world.folder(".ssh")] {
        assert_eq!(failed(client.start("go", &folder, "s5")), GatewayError::BadFolder, "{folder:?}");
    }
    client.attach("nothing", None);
    assert_eq!(client.refused("nothing"), Refusal::BadMessage);
    client.attach("../s1", None);
    assert_eq!(client.refused("../s1"), Refusal::BadMessage);
}

#[test]
fn an_ended_session_that_goes_on_is_followed_again_without_gap() {
    let world = World::new();
    let work = world.folder("work");
    world.session("s1", &work);
    let gateway = world.serve();
    let mut client = Client::enter(gateway.address, &world.window_token());
    client.attach("s1", None);
    client.say("s1", "quit");
    let mut last = 0;
    let mut next = |client: &mut Client| {
        let (seq, event) = client.event("s1");
        assert_eq!(seq, Some(last + 1), "{event:?}");
        last += 1;
        event
    };
    while !matches!(next(&mut client), SessionEvent::Ended { .. }) {}
    // Nothing runs: what is sent now is refused.
    client.say("s1", "too early");
    assert_eq!(client.refused("s1"), Refusal::BadMessage);
    world.resume("s1", &work);
    while !matches!(next(&mut client), SessionEvent::State { state: SessionState::Idle }) {}
    client.say("s1", "again");
    while !matches!(next(&mut client), SessionEvent::GuestTool { title, .. } if title == "again") {}
}

#[test]
fn coming_back_with_after_has_no_gap_and_no_duplicate() {
    let world = World::new();
    world.session("s1", &world.folder("work"));
    let gateway = world.serve();
    let token = world.window_token();
    let mut last = 0;
    let mut visits = 0;
    let mut said = false;
    let mut ended = false;
    while !ended {
        // A new connection every other time, a new attachment on the same one otherwise.
        let mut client = Client::enter(gateway.address, &token);
        for _ in 0..2 {
            client.attach("s1", Some(last));
            visits += 1;
            if !said {
                client.say("s1", "paced 3000");
                said = true;
            }
            for _ in 0..200 {
                let (seq, event) = client.event("s1");
                // After a new attach, lines of the old one are not delivered any more.
                assert_eq!(seq, Some(last + 1), "visit {visits}");
                last += 1;
                ended = matches!(&event, SessionEvent::GuestTool { title, .. } if title == "end");
                if ended {
                    break;
                }
            }
            client.send(&ToGateway::Detach { session: "s1".into() });
            if ended {
                break;
            }
            // Only once the old one is surely gone is its successor's first line unambiguous.
            client.ask(Query::Folders);
        }
    }
    assert!(visits > 5, "{visits}");
    assert!(last >= 3000);
}

#[test]
fn each_right_refuses_what_it_may_not_do() {
    let world = World::new();
    let work = world.folder("work");
    world.session("s1", &work);
    let gateway = world.serve();
    let mut owner = Client::enter(gateway.address, &world.window_token());
    owner.attach("s1", None);
    owner.say("s1", "ask");
    let ask = owner.question("s1");

    let mut reader = Client::enter(gateway.address, &world.device(Right::Read).1);
    reader.attach("s1", None);
    assert_eq!(reader.question("s1"), ask);
    let refused = [
        ToSession::Say { text: "no".into(), when: pahreba_contracts::session::When::Now, tag: None },
        ToSession::Type { data: "bm8=".into() },
        ToSession::Resize { cols: 1, rows: 1 },
        ToSession::Rename { name: "no".into() },
        ToSession::Stop,
        ToSession::Answer { ask, answer: Answer::Approved },
    ];
    for message in refused {
        reader.to("s1", message);
        assert_eq!(reader.refused("s1"), Refusal::BadMessage);
    }
    assert_eq!(failed(reader.start("go", &work, "s2")), GatewayError::NotAllowed);
    assert!(matches!(reader.ask(Query::Folders), Reply::Folders { .. }));

    let mut worker = Client::enter(gateway.address, &world.device(Right::Work).1);
    worker.attach("s1", None);
    worker.answer("s1", ask, Answer::Approved);
    assert_eq!(worker.refused("s1"), Refusal::BadMessage);
    worker.to("s1", ToSession::Hello { v: 1, after: None });
    assert_eq!(worker.refused("s1"), Refusal::BadMessage);
    assert_eq!(world.info("s1").unwrap().state, SessionState::Blocked, "nobody has answered");
    assert!(!world.saved("s1").contains(r#""type":"said""#));

    let mut approver = Client::enter(gateway.address, &world.device(Right::Approve).1);
    approver.attach("s1", None);
    approver.answer("s1", ask, Answer::Refused);
    assert_eq!(worker.tool("s1", "answer"), "answer Refused");
    // A shell can do everything the person can, so typing into one needs the highest right.
    worker.to("s1", ToSession::Type { data: "aGk=".into() });
    assert_eq!(worker.refused("s1"), Refusal::BadMessage);
    approver.to("s1", ToSession::Type { data: "aGk=".into() });
    assert_eq!(worker.tool("s1", "typed"), "typed hi");
    assert!(matches!(worker.start("go", &work, "s2"), Reply::Started { .. }));
    worker.to("s1", ToSession::Stop);
    wait_for("the stop", || (world.info("s1")?.state == SessionState::Done).then_some(()));
}

#[test]
fn foreign_pages_and_wrong_names_are_kept_out() {
    let world = World::new();
    let gateway = world.serve_with(|options| options.origins.push("tauri://localhost".into()));
    let address = gateway.address;
    let host = address.to_string();
    let port = address.port();
    let own = format!("http://{host}");
    for (host, origin) in [
        (host.as_str(), None),
        (host.as_str(), Some("http://evil.example")),
        (host.as_str(), Some("null")),
        (host.as_str(), Some(&*format!("https://{host}"))),
        (host.as_str(), Some(&*format!("{own}.evil.example"))),
        ("evil.example", Some(own.as_str())),
        // DNS rebinding: a foreign name that now points at us, with its own matching origin.
        (&*format!("evil.example:{port}"), Some(&*format!("http://evil.example:{port}"))),
    ] {
        assert_eq!(upgrade(address, host, origin).err(), Some(403), "{host} {origin:?}");
    }
    for (host, origin) in [(host.as_str(), "tauri://localhost"), (&*format!("localhost:{port}"), own.as_str())] {
        assert!(upgrade(address, host, Some(origin)).is_ok(), "{host} {origin}");
    }
    for request in [
        "GET /health HTTP/1.1\r\nHost: evil.example\r\nConnection: close\r\n\r\n".to_owned(),
        "GET /health HTTP/1.1\r\nConnection: close\r\n\r\n".to_owned(),
        format!("GET /health HTTP/1.1\r\nHost: {host}\r\nHost: evil.example\r\nConnection: close\r\n\r\n"),
        format!("GET http://evil.example/health HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n"),
    ] {
        assert_eq!(status(&http(address, &request)), 403, "{request}");
    }
    assert_eq!(status(&get(address, "/health")), 200);
}

#[test]
fn a_wrong_token_a_late_enter_and_too_many_tries() {
    let world = World::new();
    let gateway = world.serve();
    let token = world.window_token();
    let began = Instant::now();
    let mut late = Client::open(gateway.address);
    assert_eq!(late.closed(), GatewayError::NotPaired);
    assert!((Duration::from_secs(4)..Duration::from_secs(8)).contains(&began.elapsed()), "{:?}", began.elapsed());

    let first = |message: Message| {
        let mut client = Client::open(gateway.address);
        client.socket.send(message).unwrap();
        client.closed()
    };
    let json = |message: &ToGateway| Message::text(serde_json::to_string(message).unwrap());
    assert_eq!(first(json(&ToGateway::Enter { v: GATEWAY + 1, token: token.clone() })), GatewayError::OtherVersion);
    assert_eq!(first(json(&ToGateway::Detach { session: "s".into() })), GatewayError::BadMessage);
    assert_eq!(first(Message::binary(vec![1])), GatewayError::NotPaired);
    assert_eq!(first(Message::text("x".repeat(5000))), GatewayError::BadMessage);
    for wrong in ["", "0", &token[1..], &"0".repeat(64)] {
        assert_eq!(first(json(&ToGateway::Enter { v: GATEWAY, token: wrong.to_owned() })), GatewayError::NotPaired);
    }
    // After entering, what cannot be understood ends the connection too.
    let mut client = Client::enter(gateway.address, &token);
    client.socket.send(Message::text("not json")).unwrap();
    assert_eq!(client.closed(), GatewayError::BadMessage);
    // Ten failures and the address has to wait, even with the right token.
    let open = Client::open(gateway.address);
    assert_eq!(first(json(&ToGateway::Enter { v: GATEWAY, token: "no".into() })), GatewayError::NotPaired);
    let mut open = open;
    open.send(&ToGateway::Enter { v: GATEWAY, token });
    assert_eq!(open.closed(), GatewayError::NotPaired);
    let host = gateway.address.to_string();
    assert_eq!(upgrade(gateway.address, &host, Some(&format!("http://{host}"))).err(), Some(429));
    assert_eq!(status(&post_pair(gateway.address, "Content-Type: application/json\r\n", r#"{"code":"x"}"#)), 429);
}

#[test]
fn a_removed_device_is_closed_at_once_and_stays_out() {
    let world = World::new();
    world.session_with("s1", &world.folder("work"), true);
    let gateway = world.serve();
    let (id, token) = world.device(Right::Approve);
    let mut client = Client::enter(gateway.address, &token);
    client.attach("s1", None);
    client.tool("s1", "tick");
    let mut idle = Client::enter(gateway.address, &token);
    let began = Instant::now();
    // As `pahreba` in another process would do it.
    assert!(Devices::open(&world.gateway).unwrap().remove(&id).unwrap());
    assert_eq!(client.closed(), GatewayError::NotPaired);
    assert_eq!(idle.closed(), GatewayError::NotPaired);
    assert!(began.elapsed() < Duration::from_secs(2), "{:?}", began.elapsed());
    let mut again = Client::open(gateway.address);
    again.send(&ToGateway::Enter { v: GATEWAY, token });
    assert_eq!(again.closed(), GatewayError::NotPaired);
}

#[test]
fn a_damaged_device_list_closes_devices_but_not_the_window() {
    let world = World::new();
    let gateway = world.serve();
    let (_, token) = world.device(Right::Work);
    let mut client = Client::enter(gateway.address, &token);
    std::fs::write(world.gateway.join("devices.json"), "{broken").unwrap();
    assert_eq!(client.closed(), GatewayError::NotPaired);
    Client::enter(gateway.address, &world.window_token());
}

#[test]
fn pairing_over_http_works_once_and_not_for_foreign_pages_or_too_late() {
    let world = World::new();
    let gateway = world.serve();
    let address = gateway.address;
    let devices = Devices::open(&world.gateway).unwrap();
    let code = devices.pair("phone", Right::Work).unwrap();
    let body = format!(r#"{{"code":"{code}"}}"#);
    let json = "Content-Type: application/json\r\n";
    let foreign = format!("{json}Origin: http://evil.example\r\n");
    assert_eq!(status(&post_pair(address, &foreign, &body)), 403);
    // A plain form of a foreign page cannot send JSON.
    assert_eq!(status(&post_pair(address, "Content-Type: text/plain\r\n", &body)), 400);
    assert_eq!(status(&post_pair(address, json, &"x".repeat(2000))), 413);
    let good = post_pair(address, &format!("{json}Origin: http://{address}\r\n"), &body);
    assert_eq!(status(&good), 200, "{good}");
    assert!(good.contains("cache-control: no-store"), "{good}");
    let answer: serde_json::Value = serde_json::from_str(good.split("\r\n\r\n").nth(1).unwrap()).unwrap();
    assert_eq!(answer["right"], "work");
    let mut client = Client::open(address);
    client.send(&ToGateway::Enter { v: GATEWAY, token: answer["token"].as_str().unwrap().into() });
    assert!(matches!(client.next(), Some(FromGateway::Welcome { right: Right::Work, .. })));
    assert_eq!(status(&post_pair(address, json, &body)), 403, "a second time");

    let late = devices.pair("late", Right::Approve).unwrap();
    let path = world.gateway.join("devices.json");
    let mut file: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    file["codes"][0]["expires_ms"] = 1.into();
    std::fs::write(&path, serde_json::to_vec(&file).unwrap()).unwrap();
    assert_eq!(status(&post_pair(address, json, &format!(r#"{{"code":"{late}"}}"#))), 403);
    assert_eq!(devices.list().unwrap().len(), 1);
}

#[test]
fn the_window_file_is_ours_only_new_at_every_start_and_gone_after() {
    use std::os::unix::fs::PermissionsExt;
    let world = World::new();
    let file = world.gateway.join("window.json");
    let mode = |path: &std::path::Path| std::fs::metadata(path).unwrap().permissions().mode() & 0o777;
    let gateway = world.serve();
    assert!(gateway.address.ip().is_loopback());
    assert_eq!((mode(&world.gateway), mode(&file)), (0o700, 0o600));
    let first = world.window_token();
    assert_eq!(first.len(), 64);
    drop(gateway);
    assert!(!file.exists());
    let _gateway = world.serve();
    assert_ne!(world.window_token(), first);
}

#[test]
fn twenty_clients_on_ten_sessions() {
    let world = World::new();
    let work = world.folder("work");
    for n in 0..10 {
        world.session(&format!("s{n}"), &work);
    }
    let gateway = world.serve();
    let token = world.window_token();
    let mut clients: Vec<Client> = (0..20).map(|_| Client::enter(gateway.address, &token)).collect();
    for (n, client) in clients.iter_mut().enumerate() {
        client.attach(&format!("s{}", n % 10), None);
    }
    for (n, client) in clients.iter_mut().enumerate().take(10) {
        client.say(&format!("s{n}"), "paced 200");
    }
    thread::scope(|scope| {
        for (n, client) in clients.iter_mut().enumerate() {
            scope.spawn(move || {
                let id = format!("s{}", n % 10);
                let mut last = 0;
                loop {
                    let (seq, event) = client.event(&id);
                    assert_eq!(seq, Some(last + 1), "client {n}");
                    last += 1;
                    if matches!(&event, SessionEvent::GuestTool { title, .. } if title == "end") {
                        break;
                    }
                }
            });
        }
    });
}

#[test]
fn a_client_that_does_not_read_slows_nobody() {
    let world = World::new();
    world.session("s1", &world.folder("work"));
    let gateway = world.serve();
    let token = world.window_token();
    let mut silent = Client::enter(gateway.address, &token);
    silent.attach("s1", None);
    let mut busy = Client::enter(gateway.address, &token);
    busy.attach("s1", Some(0));
    let began = Instant::now();
    // 16 MiB, far more than all queues and socket buffers on the way to one client.
    busy.say("s1", "flood 4000");
    assert_eq!(busy.tool("s1", "end"), "end");
    println!("4000 events of 4 KiB with a silent client beside: {:?}", began.elapsed());
    assert!(began.elapsed() < Duration::from_secs(15));
    let mut events = 0;
    let why = loop {
        match silent.next().unwrap() {
            FromGateway::From { message: FromSession::Refused { why }, .. } => break why,
            FromGateway::From { .. } => events += 1,
            _ => {}
        }
    };
    assert_eq!(why, Refusal::TooSlow);
    assert!(events < 4000, "{events}");
}

#[test]
fn a_killed_gateway_does_not_disturb_a_session() {
    let world = World::new();
    world.session_with("s1", &world.folder("work"), true);
    let pid = world.info("s1").unwrap().title;
    let (first, address) = world.serve_apart(SocketAddr::from(([127, 0, 0, 1], 0)));
    let token = world.window_token();
    let mut client = Client::enter(address, &token);
    client.attach("s1", None);
    let mut last = 0;
    for _ in 0..30 {
        last = client.event("s1").0.unwrap_or(last);
    }
    // Killed, not asked to stop.
    drop(first);
    let ticks = || world.saved("s1").matches("tick ").count();
    let then = ticks();
    wait_for("more work", || (ticks() > then + 30).then_some(()));
    let info = world.info("s1").unwrap();
    assert!(info.state.is_live() && info.title == pid);

    let (_second, address) = world.serve_apart(SocketAddr::from(([127, 0, 0, 1], 0)));
    assert_ne!(world.window_token(), token);
    let mut client = Client::enter(address, &world.window_token());
    client.attach("s1", Some(last));
    assert_eq!(client.event("s1").0, Some(last + 1));
}

fn ps(args: &[&str]) -> String {
    String::from_utf8_lossy(&Command::new("ps").args(args).output().unwrap().stdout).into_owned()
}

/// Threads and open sockets of a process.
fn footprint(pid: u32) -> (usize, usize) {
    #[cfg(target_os = "linux")]
    {
        let threads = std::fs::read_dir(format!("/proc/{pid}/task")).unwrap().count();
        let sockets = std::fs::read_dir(format!("/proc/{pid}/fd"))
            .unwrap()
            .filter(|f| {
                std::fs::read_link(f.as_ref().unwrap().path()).is_ok_and(|l| l.to_string_lossy().starts_with("socket:"))
            })
            .count();
        (threads, sockets)
    }
    #[cfg(not(target_os = "linux"))]
    {
        let threads = ps(&["-M", "-p", &pid.to_string()]).lines().count() - 1;
        let out = Command::new("/usr/sbin/lsof").args(["-n", "-P", "-p", &pid.to_string()]).output().unwrap();
        let sockets = String::from_utf8_lossy(&out.stdout)
            .lines()
            .filter(|l| l.contains(" unix ") || l.contains(" IPv4 "))
            .count();
        (threads, sockets)
    }
}

#[test]
fn detaching_200_times_leaves_no_thread_and_no_socket() {
    let world = World::new();
    world.session("s1", &world.folder("work"));
    let (gateway, address) = world.serve_apart(SocketAddr::from(([127, 0, 0, 1], 0)));
    let mut client = Client::enter(address, &world.window_token());
    let round = |client: &mut Client| {
        client.attach("s1", None);
        client.event("s1");
        client.send(&ToGateway::Detach { session: "s1".into() });
    };
    round(&mut client);
    client.ask(Query::Folders);
    // Idle threads of the runtime for blocking work go away after ten seconds; count without them.
    thread::sleep(Duration::from_secs(11));
    let before = footprint(gateway.0.id());
    for _ in 0..200 {
        round(&mut client);
    }
    // The same without waiting for anything to arrive.
    for _ in 0..50 {
        client.attach("s1", None);
        client.send(&ToGateway::Detach { session: "s1".into() });
    }
    wait_for("threads and sockets to go", || (footprint(gateway.0.id()) == before).then_some(()));
    println!("threads and sockets before and after 250 attachments: {before:?}");
    // The session has its places free again: it serves at most 32 clients.
    let direct: Vec<_> = (0..30).map(|_| pahreba_host::connect(&world.sessions, "s1", None).unwrap()).collect();
    drop(direct);
}

#[test]
fn memory_and_start_time_with_twenty_idle_sessions() {
    let world = World::new();
    let work = world.folder("work");
    for n in 0..20 {
        world.session(&format!("s{n}"), &work);
    }
    let began = Instant::now();
    let (gateway, address) = world.serve_apart(SocketAddr::from(([127, 0, 0, 1], 0)));
    let mut client = Client::enter(address, &world.window_token());
    client.until(|m| match m {
        FromGateway::Sessions { sessions } => (sessions.len() == 20).then_some(()),
        _ => None,
    });
    let started = began.elapsed();
    for n in 0..20 {
        client.attach(&format!("s{n}"), None);
    }
    let mut shown = std::collections::HashSet::new();
    client.until(|m| {
        if let FromGateway::From { session, .. } = m {
            shown.insert(session);
        }
        (shown.len() == 20).then_some(())
    });
    thread::sleep(Duration::from_secs(5));
    let pid = gateway.0.id().to_string();
    let line = ps(&["-o", "rss=,time=", "-p", &pid]);
    let rss: u64 = line.split_whitespace().next().unwrap().parse().unwrap();
    println!("start to list of 20 sessions: {started:?}; with all shown: {} KiB resident, CPU {line:?}", rss);
    assert!(rss < 100 * 1024, "{rss}");
    assert!(TcpStream::connect(address).is_ok());
}
