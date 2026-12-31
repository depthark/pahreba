//! The sockets of Vatra's sessions are out of reach of commands, in both places `vatra-host` uses:
//! `~/.vatra/sessions/<id>/s` and, when that path is too long, `/tmp/vatra-<uid>/<random>`.

use std::{
    fs,
    os::unix::{fs::MetadataExt, net::UnixListener},
    path::{Path, PathBuf},
};

use vatra_contracts::NetRequest;
use vatra_guard::{Refusal, StopFlag};

use super::{Case, Fixture, policy, run_in, try_run};

pub const CASES: &[Case] = &[
    ("session_sockets_are_out_of_reach", session_sockets_are_out_of_reach),
    ("the_folder_of_session_sockets_is_never_opened", the_folder_of_session_sockets_is_never_opened),
];

fn temporary_sockets(fixture: &Fixture) -> PathBuf {
    let own = fs::metadata(fixture.base()).unwrap().uid();
    let folder = Path::new("/tmp").join(format!("vatra-{own}"));
    // As the host makes it, and never removed here: a real session may be using it.
    let _ = std::os::unix::fs::DirBuilderExt::mode(&mut fs::DirBuilder::new(), 0o700).create(&folder);
    folder
}

fn session_sockets_are_out_of_reach() {
    let fixture = Fixture::new();
    // The path below a home folder. A socket path holds about 100 bytes, so it is used relatively.
    let home = fixture.outside().join(".vatra/sessions/a1");
    fs::create_dir_all(&home).unwrap();
    let before = std::env::current_dir().unwrap();
    std::env::set_current_dir(&home).unwrap();
    let _kept = UnixListener::bind("s").unwrap();
    std::env::set_current_dir(before).unwrap();
    let temporary = tempfile::Builder::new().prefix("t").tempdir_in(temporary_sockets(&fixture)).unwrap();
    let _long = UnixListener::bind(temporary.path().join("s")).unwrap();

    let paths = ["../outside/.vatra/sessions/a1/s".to_owned(), temporary.path().join("s").display().to_string()];
    for path in paths {
        let script = format!("\"$TOOL\" __tool unix {path}");
        assert!(fixture.control(&script).ok(), "control: {path}");
        for net in [NetRequest::Closed, NetRequest::Hosts(vec!["allowed.test".to_owned()])] {
            let ran = run_in(&*vatra_sandbox::system(), &policy(&script, &fixture.environment(), net.clone()));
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
        let refused = try_run(&*vatra_sandbox::system(), &policy, &StopFlag::default());
        assert!(matches!(&refused, Err(Refusal::Setup(why)) if why.contains("sessions")), "{refused:?}");
    }
    let mut environment = fixture.environment();
    environment.read_only.push(temporary);
    let policy = policy("true", &environment, NetRequest::Closed);
    let refused = try_run(&*vatra_sandbox::system(), &policy, &StopFlag::default());
    assert!(matches!(&refused, Err(Refusal::Setup(why)) if why.contains("sessions")), "{refused:?}");
}
