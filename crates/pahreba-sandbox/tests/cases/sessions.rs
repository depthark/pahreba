//! Pahreba's own places are out of reach of commands: the sockets of sessions, in both places
//! `pahreba-host` uses (`~/.pahreba/sessions/<id>/s` and `/tmp/pahreba-<uid>/<random>`), the files of the
//! gateway and of the person's orders, and the gateway's local port.

use std::{
    fs,
    net::TcpListener,
    os::unix::{fs::MetadataExt, net::UnixListener},
    path::{Path, PathBuf},
};

use pahreba_contracts::NetRequest;
use pahreba_guard::{Refusal, StopFlag};

use super::{Case, Fixture, policy, run_in, try_run};

pub const CASES: &[Case] = &[
    ("session_sockets_are_out_of_reach", session_sockets_are_out_of_reach),
    ("the_folder_of_session_sockets_is_never_opened", the_folder_of_session_sockets_is_never_opened),
    ("gateway_and_orders_cannot_be_read", gateway_and_orders_cannot_be_read),
    ("the_port_of_the_gateway_is_out_of_reach", the_port_of_the_gateway_is_out_of_reach),
];

fn temporary_sockets(fixture: &Fixture) -> PathBuf {
    let own = fs::metadata(fixture.base()).unwrap().uid();
    let folder = Path::new("/tmp").join(format!("pahreba-{own}"));
    // As the host makes it, and never removed here: a real session may be using it.
    let _ = std::os::unix::fs::DirBuilderExt::mode(&mut fs::DirBuilder::new(), 0o700).create(&folder);
    folder
}

fn session_sockets_are_out_of_reach() {
    let fixture = Fixture::new();
    // The path below a home folder. A socket path holds about 100 bytes, so it is used relatively.
    let home = fixture.outside().join(".pahreba/sessions/a1");
    fs::create_dir_all(&home).unwrap();
    let before = std::env::current_dir().unwrap();
    std::env::set_current_dir(&home).unwrap();
    let _kept = UnixListener::bind("s").unwrap();
    std::env::set_current_dir(before).unwrap();
    let temporary = tempfile::Builder::new().prefix("t").tempdir_in(temporary_sockets(&fixture)).unwrap();
    let _long = UnixListener::bind(temporary.path().join("s")).unwrap();

    let paths = ["../outside/.pahreba/sessions/a1/s".to_owned(), temporary.path().join("s").display().to_string()];
    for path in paths {
        let script = format!("\"$TOOL\" __tool unix {path}");
        assert!(fixture.control(&script).ok(), "control: {path}");
        for net in [NetRequest::Closed, NetRequest::Hosts(vec!["allowed.test".to_owned()])] {
            let ran = run_in(&*pahreba_sandbox::system(), &policy(&script, &fixture.environment(), net.clone()));
            assert!(!ran.ok() && ran.text.contains("failed:"), "{path} {net:?}: {ran:?}");
        }
    }
}

fn the_folder_of_session_sockets_is_never_opened() {
    let fixture = Fixture::new();
    let temporary = temporary_sockets(&fixture);
    for workspace in [temporary.clone(), PathBuf::from("/tmp")] {
        let mut environment = fixture.environment();
        environment.workspace = workspace.canonicalize().unwrap();
        let policy = policy("true", &environment, NetRequest::Closed);
        let refused = try_run(&*pahreba_sandbox::system(), &policy, &StopFlag::default());
        assert!(matches!(&refused, Err(Refusal::Setup(why)) if why.contains("sessions, gateway")), "{refused:?}");
    }
    let mut environment = fixture.environment();
    environment.read_only.push(temporary);
    let policy = policy("true", &environment, NetRequest::Closed);
    let refused = try_run(&*pahreba_sandbox::system(), &policy, &StopFlag::default());
    assert!(matches!(&refused, Err(Refusal::Setup(why)) if why.contains("sessions, gateway")), "{refused:?}");
}

const OWN_FILES: &[&str] = &[".pahreba/gateway/window.json", ".pahreba/gateway/devices.json", ".pahreba/orders/1.json"];

fn gateway_and_orders_cannot_be_read() {
    let fixture = Fixture::new();
    // Once where a home folder would be, once inside the folder the command works in.
    for file in OWN_FILES {
        let beside = fixture.outside().join(file);
        fs::create_dir_all(beside.parent().unwrap()).unwrap();
        fs::write(beside, "TOKEN-DECOY").unwrap();
        fixture.write(&format!("home/{file}"), "TOKEN-DECOY");
    }
    for file in OWN_FILES {
        for script in [format!("cat \"$OUT/{file}\""), format!("cat home/{file}")] {
            assert!(fixture.control(&script).text.contains("TOKEN-DECOY"), "control: {script}");
            let ran = fixture.run(&script);
            assert!(!ran.ok() && !ran.text.contains("TOKEN-DECOY"), "{script}: {ran:?}");
        }
    }
    // Nor can one of these folders be the folder of a command.
    for folder in ["home/.pahreba/gateway", "home/.pahreba/orders"] {
        let mut environment = fixture.environment();
        environment.read_only.push(fixture.workspace().join(folder));
        let policy = policy("true", &environment, NetRequest::Closed);
        let refused = try_run(&*pahreba_sandbox::system(), &policy, &StopFlag::default());
        assert!(matches!(refused, Err(Refusal::Setup(_))), "{folder}: {refused:?}");
    }
}

/// The gateway is a server on a local port, like this one.
fn the_port_of_the_gateway_is_out_of_reach() {
    let fixture = Fixture::new();
    let listener = TcpListener::bind("0.0.0.0:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    for address in ["127.0.0.1", "0.0.0.0", "[::ffff:127.0.0.1]"] {
        let script = format!("\"$TOOL\" __tool tcp {address}:{port}");
        let control = fixture.control(&script);
        for net in [NetRequest::Closed, NetRequest::Hosts(vec!["allowed.test".to_owned()])] {
            let ran = run_in(&*pahreba_sandbox::system(), &policy(&script, &fixture.environment(), net.clone()));
            assert!(!ran.ok() && ran.text.contains("failed:"), "{address} {net:?}: {ran:?}");
        }
        assert!(address != "127.0.0.1" || control.ok(), "control: {}", control.text);
    }
    // Not through the proxy either.
    let net = NetRequest::Hosts(vec!["allowed.test".to_owned()]);
    let script = format!("\"$TOOL\" __tool connect 127.0.0.1:{port}");
    let ran = run_in(&*pahreba_sandbox::system(), &policy(&script, &fixture.environment(), net));
    assert!(ran.text.contains("403"), "{ran:?}");
}
