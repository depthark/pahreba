//! Prototype of the profile proposed in `SANDBOX.md`: the whole conversation runs under
//! `sandbox-exec`, and the fake agent tries what it must and must not be able to do.

use std::{
    io::{BufRead, BufReader, Read, Write},
    net::{Ipv4Addr, TcpListener, TcpStream},
    os::unix::net::UnixListener,
    path::Path,
    thread,
};

use pahreba_guests::AgentEntry;

use super::{
    Test,
    rig::{Running, Temp, entry},
};

pub const TESTS: &[Test] = &[("seatbelt_profile_holds_a_guest", seatbelt_profile_holds_a_guest)];

const PROFILE: &str = r#"(version 1)
(deny default)
(allow process-fork)
(allow process-exec)
(allow signal (target same-sandbox))
(deny process-info*)
(allow process-info* (target same-sandbox))
(allow sysctl-read (sysctl-name-prefix "hw.") (sysctl-name-prefix "vm.") (sysctl-name "kern.argmax")
  (sysctl-name "kern.osrelease") (sysctl-name "kern.osversion") (sysctl-name "kern.usrstack64"))
(allow file-read-data (literal "/"))
(allow file-read-metadata (literal "/tmp") (literal "/var") (literal "/etc") (path-ancestors (param "PROGRAM"))
  (path-ancestors (param "WORK")) (path-ancestors (param "SETTINGS")) (path-ancestors (param "SCRATCH")))
(allow file-read* file-map-executable (subpath "/usr") (subpath "/bin") (subpath "/System") (subpath "/Library/Apple")
  (subpath "/private/var/db/dyld") (subpath "/private/var/select") (subpath "/private/etc")
  (subpath (param "PROGRAM")) (subpath (param "WORK")) (subpath (param "SETTINGS")) (subpath (param "SCRATCH")))
(allow file-read* (literal "/dev/null") (literal "/dev/zero") (literal "/dev/random") (literal "/dev/urandom")
  (subpath "/dev/fd"))
(allow file-write* (literal "/dev/null") (subpath "/dev/fd")
  (subpath (param "WORK")) (subpath (param "SETTINGS")) (subpath (param "SCRATCH")))
(allow network-outbound (remote ip (param "PROXY")))
"#;

/// A local model provider, and the port that reaches it.
fn provider() -> u16 {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let _ = stream.write_all(b"model says hi");
        }
    });
    port
}

/// Stands in for our proxy: CONNECT to one name, which leads to the fake provider.
fn proxy(provider: u16) -> u16 {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            thread::spawn(move || serve(stream, provider));
        }
    });
    port
}

fn serve(mut client: TcpStream, provider: u16) {
    let mut reader = BufReader::new(client.try_clone().unwrap());
    let mut first = String::new();
    let _ = reader.read_line(&mut first);
    let mut rest = String::new();
    while reader.read_line(&mut rest).is_ok_and(|read| read > 2) {}
    if first.starts_with("CONNECT provider.test:443 ") {
        let mut answer = String::new();
        let _ = TcpStream::connect((Ipv4Addr::LOCALHOST, provider)).unwrap().read_to_string(&mut answer);
        let _ = write!(client, "HTTP/1.1 200 OK\r\n\r\n{answer}");
    } else {
        let _ = write!(client, "HTTP/1.1 403 Forbidden\r\n\r\n");
    }
}

struct Home {
    root: Temp,
    env: Vec<(String, String)>,
    _socket: UnixListener,
}

/// A fake home with the agent's settings, a decoy secret and a session socket of Pahreba.
fn home(proxy: u16, provider: u16) -> Home {
    let root = Temp::new();
    let at = |path: &str| root.0.join(path);
    for folder in ["h/.fake-agent", "h/.ssh", "h/.pahreba", "tmp"] {
        std::fs::create_dir_all(at(folder)).unwrap();
    }
    std::fs::write(at("h/.fake-agent/auth.json"), "{}").unwrap();
    std::fs::write(at("h/.ssh/id_decoy"), "decoy").unwrap();
    let socket = UnixListener::bind(at("h/.pahreba/s")).unwrap();
    let text = |path: &Path| path.to_string_lossy().into_owned();
    let env = [
        ("PATH", "/usr/bin:/bin".to_owned()),
        ("HOME", text(&at("h"))),
        ("TMPDIR", text(&at("tmp"))),
        ("HTTPS_PROXY", format!("http://127.0.0.1:{proxy}")),
        ("PROBE_SETTINGS", text(&at("h/.fake-agent"))),
        ("PROBE_SECRET", text(&at("h/.ssh/id_decoy"))),
        ("PROBE_SOCKET", text(&at("h/.pahreba/s"))),
        ("PROBE_DIRECT", provider.to_string()),
    ];
    let env = env.into_iter().map(|(name, value)| (name.to_owned(), value)).collect();
    Home { root, env, _socket: socket }
}

fn probe_in(run: &Running) -> String {
    run.session.say("probe");
    run.session.wait_idle(2);
    run.session.text()
}

fn seatbelt_profile_holds_a_guest() {
    let provider = provider();
    let proxy = proxy(provider);
    let home = home(proxy, provider);

    // Without the sandbox everything is within reach, so the probe does find things.
    let free = Running::start(&[], |options| options.env.clone_from(&home.env));
    let found = probe_in(&free);
    assert_eq!(
        found,
        "work=yes login=yes save=yes secret=yes secret-by-tool=yes socket=yes direct=yes provider=yes \
         other-host=no own-sandbox=yes "
    );
    drop(free);

    let inner = entry(&[]);
    let program = Path::new(&inner.program);
    let held = Running::start(&[], |options| {
        let define = |name: &str, value: &Path| ["-D".to_owned(), format!("{name}={}", value.display())];
        let mut args = vec!["-p".to_owned(), PROFILE.to_owned()];
        args.extend(define("PROGRAM", program.parent().unwrap()));
        args.extend(define("WORK", &options.folder.canonicalize().unwrap()));
        args.extend(define("SETTINGS", &home.root.0.join("h/.fake-agent")));
        args.extend(define("SCRATCH", &home.root.0.join("tmp")));
        args.extend(["-D".to_owned(), format!("PROXY=localhost:{proxy}")]);
        args.push(inner.program.clone());
        args.extend(inner.args.clone());
        options.agent = AgentEntry { program: "/usr/bin/sandbox-exec".into(), args, ..inner.clone() };
        options.env.clone_from(&home.env);
    });
    assert_eq!(
        probe_in(&held),
        "work=yes login=yes save=yes secret=no secret-by-tool=no socket=no direct=no provider=yes \
         other-host=no own-sandbox=no "
    );
}
