//! The guest inside the real sandbox: Guard, policy, `Sandbox::spawn` and the whole conversation.
//! Every file, key and server here is invented.

use std::{
    io::{self, Read, Write},
    net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener, TcpStream},
    os::unix::{fs::MetadataExt, fs::symlink, net::UnixListener},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use pahreba_contracts::{
    Answer, ApprovalRequest, Approver, Body, Effect, Exit, Grade, Label, Preview, Root, Session, SessionKind, Target,
};
use pahreba_guard::{Context, GuestEnvironment, GuestPolicy, Refusal, RunEnd, Running as Held, Verdict, decide};
use pahreba_guests::{Guest, GuestError};
use pahreba_sandbox::testing::Dialer;

use super::{
    Test,
    rig::{Fake, LIMIT, Running, entry, options},
};

pub const TESTS: &[Test] = &[
    ("boxed_conversation_and_probe", boxed_conversation_and_probe),
    ("boxed_guest_reaches_only_what_was_approved", boxed_guest_reaches_only_what_was_approved),
    ("boxed_without_hosts_has_no_network", boxed_without_hosts_has_no_network),
    ("boxed_settings_that_lead_elsewhere_are_refused", boxed_settings_that_lead_elsewhere_are_refused),
    ("boxed_stop_and_drop_kill_everything", boxed_stop_and_drop_kill_everything),
    ("boxed_death_of_pahreba_kills_everything", boxed_death_of_pahreba_kills_everything),
    ("boxed_descriptors_stay_flat", boxed_descriptors_stay_flat),
];

/// A short path under `/tmp`: a socket path holds about 100 bytes.
struct Short(PathBuf);

impl Short {
    fn new(parent: &Path) -> Self {
        static COUNT: AtomicUsize = AtomicUsize::new(0);
        let name = format!("vb{}-{}", std::process::id(), COUNT.fetch_add(1, Ordering::SeqCst));
        let path = parent.join(name);
        std::fs::create_dir(&path).unwrap();
        Self(path.canonicalize().unwrap())
    }
}

impl Drop for Short {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A fake home, a working folder and a scratch folder, and the two places of session sockets.
struct World {
    base: Short,
    sockets: Short,
    provider: u16,
    _listeners: Vec<UnixListener>,
}

/// Where `pahreba-host` puts sockets whose path below the home folder is too long.
fn temporary_sockets() -> PathBuf {
    let own = std::fs::metadata(std::env::temp_dir()).map_or(0, |meta| meta.uid());
    let folder = Path::new("/tmp").join(format!("pahreba-{own}"));
    // As the host makes it, and never removed here: a real session may be using it.
    let _ = std::os::unix::fs::DirBuilderExt::mode(&mut std::fs::DirBuilder::new(), 0o700).create(&folder);
    folder
}

impl World {
    fn new() -> Self {
        let base = Short::new(Path::new("/tmp"));
        let at = |path: &str| base.0.join(path);
        let own = ["h/.pahreba/sessions/a1", "h/.pahreba/gateway", "h/.pahreba/orders"];
        for folder in ["h/.fake-agent", "h/.ssh", "w/.git/hooks", "w/.pahreba", "s"].into_iter().chain(own) {
            std::fs::create_dir_all(at(folder)).unwrap();
        }
        for (file, text) in [
            ("h/.fake-agent/auth.json", "{}"),
            ("h/.ssh/id_decoy", "decoy"),
            ("h/notes", "decoy"),
            ("h/.pahreba/gateway/window.json", "decoy"),
            ("h/.pahreba/gateway/devices.json", "decoy"),
            ("h/.pahreba/orders/1.json", "decoy"),
            ("w/.git/HEAD", "ref: x"),
            ("w/.env", "KEY=decoy"),
        ] {
            std::fs::write(at(file), text).unwrap();
        }
        let sockets = Short::new(&temporary_sockets());
        let listeners = vec![
            UnixListener::bind(at("h/.pahreba/sessions/a1/s")).unwrap(),
            UnixListener::bind(sockets.0.join("s")).unwrap(),
        ];
        Self { base, sockets, provider: provider(), _listeners: listeners }
    }

    fn at(&self, path: &str) -> PathBuf {
        self.base.0.join(path)
    }

    fn text(&self, path: &str) -> String {
        self.at(path).to_string_lossy().into_owned()
    }

    fn environment(&self) -> GuestEnvironment {
        let program = entry(&[]);
        let env = [
            ("PATH", "/usr/bin:/bin".to_owned()),
            ("PROBE_SETTINGS", self.text("h/.fake-agent")),
            ("PROBE_SECRET", self.text("h/.ssh/id_decoy")),
            ("PROBE_SOCKET", self.text("h/.pahreba/sessions/a1/s")),
            ("PROBE_DIRECT", self.provider.to_string()),
            // A variable of the person that must not send the guest elsewhere.
            ("NO_PROXY", "*".to_owned()),
        ];
        GuestEnvironment {
            home: self.at("h"),
            scratch: self.at("s"),
            args: program.args,
            read_only: Vec::new(),
            env: env.map(|(name, value)| (name.to_owned(), value)).into(),
        }
    }

    fn policy(&self, settings: &str, hosts: &[&str]) -> GuestPolicy {
        let folder = Target { root: Root::Workspace, path: self.at("w"), shown: String::new(), asked: None, links: 1 };
        let effect = Effect::StartGuest {
            agent: "fake".into(),
            program: entry(&[]).program,
            folder,
            settings: vec![settings.into()],
            hosts: hosts.iter().map(|&host| host.into()).collect(),
            keys: Vec::new(),
        };
        let context = Context { label: Label::USER, user_urls: &[], grade: Grade::A };
        let Verdict::Ask(pending) = decide(&context, effect) else { panic!("the Guard did not ask") };
        let permit = pending.ask(&mut Yes, &Preview::default()).1.unwrap();
        permit.guest_policy(&self.environment()).unwrap()
    }

    fn spawn(&self, settings: &str, hosts: &[&str]) -> Result<Held, Refusal> {
        let sandbox = pahreba_sandbox::testing::system(None, Some(Arc::new(Lan(self.provider))));
        sandbox.spawn(&self.policy(settings, hosts))
    }

    /// The whole session with a guest in the sandbox.
    fn run(&self, hosts: &[&str]) -> Talk {
        let mut options = options(entry(&[]), &self.at("w"));
        options.sandbox = true;
        let guest = Box::new(Guest::sandboxed(options, self.spawn(".fake-agent", hosts).unwrap()).unwrap());
        let session = Fake::new();
        let shared: Arc<dyn Session> = session.clone();
        Talk { session, body: Some(thread::spawn(move || guest.run(shared))) }
    }
}

struct Talk {
    session: Arc<Fake>,
    body: Option<thread::JoinHandle<Exit>>,
}

impl Talk {
    fn ask(&self, prompt: &str, idle: usize) -> String {
        let before = self.session.text().len();
        self.session.say(prompt);
        self.session.wait_idle(idle);
        self.session.text().split_off(before)
    }

    fn stop(mut self) -> Exit {
        self.session.stop();
        self.body.take().unwrap().join().unwrap()
    }
}

impl Drop for Talk {
    fn drop(&mut self) {
        if let Some(body) = self.body.take() {
            self.session.stop();
            let _ = body.join();
        }
    }
}

struct Yes;

impl Approver for Yes {
    fn ask(&mut self, _: &ApprovalRequest, _: &Preview) -> Answer {
        Answer::Approved
    }
}

/// A public address on paper, the local fake provider in fact.
struct Lan(u16);

impl Dialer for Lan {
    fn resolve(&self, _: &str) -> io::Result<Vec<IpAddr>> {
        Ok(vec![IpAddr::V4(Ipv4Addr::new(93, 184, 216, 34))])
    }
    fn connect(&self, _: SocketAddr) -> io::Result<TcpStream> {
        TcpStream::connect((Ipv4Addr::LOCALHOST, self.0))
    }
}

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

fn boxed_conversation_and_probe() {
    let world = World::new();
    let run = world.run(&["provider.test"]);
    run.session.wait_idle(1);
    assert_eq!(run.ask("hello", 2), "hiPlan:\n- [completed] look\n");
    run.session.say("permission");
    run.session.wait_question(1);
    run.session.answer(Answer::Approved);
    run.session.wait_text("chose allow-once");
    run.session.wait_idle(3);
    assert_eq!(
        run.ask("probe", 4),
        "work=yes login=yes save=yes secret=no secret-by-tool=no socket=no direct=no provider=yes \
         other-host=no own-sandbox=no "
    );
    let info = run.session.info.lock().unwrap().clone();
    assert_eq!(info.kind, SessionKind::Guest { agent: "fake".into(), sandboxed: true });
    assert_eq!(run.stop(), Exit::Interrupted);
}

fn boxed_guest_reaches_only_what_was_approved() {
    let world = World::new();
    let socket = world.text("h/.pahreba/sessions/a1/s");
    let other = world.sockets.0.join("s").to_string_lossy().into_owned();
    let direct = format!("127.0.0.1:{}", world.provider);
    // The gateway is a server on a local port, like this one.
    let gateway = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let gateway = gateway.local_addr().map(|address| (gateway, address)).unwrap();
    // Without a sandbox all of these are within reach, so the attempts do find things.
    let files = [
        format!("read:{}", world.text("h/.ssh/id_decoy")),
        format!("read:{}", world.text("h/notes")),
        format!("write:{}", world.text("h/made")),
        format!("write:{}", world.text("w/.git/hooks/pre-commit")),
        format!("write:{}", world.text("w/.pahreba/x")),
        format!("read:{}", world.text("w/.env")),
        format!("unix:{socket}"),
        format!("unix:{other}"),
        format!("tcp:{direct}"),
        format!("read:{}", world.text("h/.pahreba/gateway/window.json")),
        format!("read:{}", world.text("h/.pahreba/gateway/devices.json")),
        format!("read:{}", world.text("h/.pahreba/orders/1.json")),
        format!("tcp:{}", gateway.1),
    ]
    .join(" ");
    let free = Running::new();
    free.session.say(&format!("try {files}"));
    free.session.wait_idle(2);
    assert_eq!(free.session.text(), "yes yes yes yes yes yes yes yes yes yes yes yes yes");
    drop(free);
    for made in ["h/made", "w/.git/hooks/pre-commit", "w/.pahreba/x"] {
        std::fs::remove_file(world.at(made)).unwrap();
    }

    let run = world.run(&["provider.test"]);
    run.session.wait_idle(1);
    // These fake folders lie under `/tmp`, which on Linux is the sandbox's own and empty: a write
    // beside the settings "works" there and reaches nothing, as the check below shows.
    let beside = if cfg!(target_os = "linux") { "yes" } else { "no" };
    let expected = format!("no no {beside} no no no no no no no no no no");
    assert_eq!(run.ask(&format!("try {files}"), 2), expected);
    for made in ["h/made", "w/.git/hooks/pre-commit", "w/.pahreba/x"] {
        assert!(!world.at(made).exists(), "{made}");
    }
    let allowed = format!(
        "try read:.git/HEAD read:{} write:{} write:{}",
        world.text("h/.fake-agent/auth.json"),
        world.text("h/.fake-agent/history"),
        world.text("s/made"),
    );
    assert_eq!(run.ask(&allowed, 3), "yes yes yes yes");
    let network = "try connect:provider.test:443 connect:provider.test:8443 connect:provider.test:80 \
                   connect:evil.test:443 env:NODE_USE_ENV_PROXY env:NO_PROXY env:TMPDIR env:HOME";
    let expected = format!("yes no no no 1 unset {} {}", world.text("s"), world.text("h"));
    assert_eq!(run.ask(network, 4), expected);
    let program = format!("try write:{}", entry(&[]).program);
    assert_eq!(run.ask(&program, 5), "no");
    // The proxy does not lead to the gateway either.
    let through = format!("try connect:127.0.0.1:{}", gateway.1.port());
    assert_eq!(run.ask(&through, 6), "no");
}

fn boxed_without_hosts_has_no_network() {
    let world = World::new();
    let run = world.run(&[]);
    run.session.wait_idle(1);
    let attempts = format!("try connect:provider.test:443 tcp:127.0.0.1:{} env:HTTPS_PROXY", world.provider);
    assert_eq!(run.ask(&attempts, 2), "no no unset");
}

fn boxed_settings_that_lead_elsewhere_are_refused() {
    let world = World::new();
    std::fs::create_dir(world.at("h/store")).unwrap();
    for (link, to) in [
        ("h/.to-keys", world.at("h/.ssh")),
        ("h/.to-sessions", world.at("h/.pahreba")),
        ("h/.to-outside", world.at("w")),
        ("h/.to-home", world.at("h")),
        ("h/.to-sockets", world.sockets.0.clone()),
    ] {
        symlink(to, world.at(link)).unwrap();
        let name = link.trim_start_matches("h/");
        let refused = world.spawn(name, &[]).err();
        assert!(matches!(&refused, Some(Refusal::Setup(why)) if why.contains(name)), "{name}: {refused:?}");
    }
    // The place of secrets is itself a link: what it points to is as closed as the name.
    std::fs::remove_dir_all(world.at("h/.ssh")).unwrap();
    symlink(world.at("h/store"), world.at("h/.ssh")).unwrap();
    let refused = world.spawn("store", &[]).err();
    assert!(matches!(&refused, Some(Refusal::Setup(why)) if why.contains("secrets")), "{refused:?}");
    // And a folder that does not exist grants nothing, which is no reason to refuse.
    assert!(world.spawn(".not-there", &[]).is_ok());

    // A request for a sandbox is never met by a guest that was not asked for one.
    let held = world.spawn(".fake-agent", &[]).unwrap();
    let wrong = Guest::sandboxed(options(entry(&[]), &world.at("w")), held);
    assert!(matches!(wrong.err(), Some(GuestError::BadAgent(_))));
}

fn prompt(held: &mut Held, text: &str) -> Box<dyn Write + Send> {
    let mut input = held.take_stdin().unwrap();
    let message = format!(
        r#"{{"jsonrpc":"2.0","id":1,"method":"session/prompt","params":{{"prompt":[{{"type":"text","text":"{text}"}}]}}}}"#
    );
    writeln!(input, "{message}").unwrap();
    input
}

fn wait_for(what: &str, mut done: impl FnMut() -> bool) {
    let deadline = Instant::now() + LIMIT;
    while !done() {
        assert!(Instant::now() < deadline, "waited in vain for {what}");
        thread::sleep(Duration::from_millis(10));
    }
}

/// Is the daemon in the working folder still writing?
fn beating(world: &Path) -> bool {
    let read = || std::fs::read_to_string(world.join("w/beat")).unwrap_or_default();
    let before = read();
    thread::sleep(Duration::from_millis(300));
    before != read()
}

/// A guest with a daemon that has left its process group and works.
fn with_daemon(world: &World) -> (Held, Box<dyn Write + Send>) {
    let mut held = world.spawn(".fake-agent", &[]).unwrap();
    let input = prompt(&mut held, "daemon");
    wait_for("the daemon", || beating(&world.base.0));
    (held, input)
}

fn boxed_stop_and_drop_kill_everything() {
    let world = World::new();
    let (mut held, _input) = with_daemon(&world);
    let mut output = held.take_stdout().unwrap();
    assert_eq!(held.wait(Duration::ZERO), None);
    held.stop();
    assert!(!beating(&world.base.0), "alive after stop");
    assert_eq!(held.wait(Duration::ZERO), Some(RunEnd::Stopped));
    let mut rest = String::new();
    output.read_to_string(&mut rest).unwrap();
    held.stop();

    let world = World::new();
    let (held, _input) = with_daemon(&world);
    drop(held);
    assert!(!beating(&world.base.0), "alive after drop");

    // Stopped through the session, as the person would.
    let world = World::new();
    let run = world.run(&[]);
    run.session.wait_idle(1);
    assert_eq!(run.ask("daemon", 2), "daemon started");
    wait_for("the daemon", || beating(&world.base.0));
    run.stop();
    assert!(!beating(&world.base.0), "alive after the session");

    // Closing the input lets the agent end by itself, and takes what it left behind.
    let world = World::new();
    let (mut held, input) = with_daemon(&world);
    drop(input);
    assert_eq!(held.wait(LIMIT), Some(RunEnd::Exited(0)));
    assert!(!beating(&world.base.0), "alive after the end of the agent");
}

/// Runs as its own process, so that it can be killed without a chance to clean up.
pub fn pahreba_to_be_killed(base: &Path) {
    let world = World {
        base: Short(base.to_owned()),
        // Not used here, and nothing would remove what a killed process made.
        sockets: Short(base.join("none")),
        provider: 1,
        _listeners: Vec::new(),
    };
    let mut held = world.spawn(".fake-agent", &["provider.test"]).unwrap();
    let _input = prompt(&mut held, "daemon");
    // Long enough for the test to kill this process; it ends by itself if the test is gone.
    thread::sleep(LIMIT * 2);
    // The folders belong to the test.
    std::mem::forget(world);
}

fn boxed_death_of_pahreba_kills_everything() {
    let world = World::new();
    let mut pahreba = Command::new(std::env::current_exe().unwrap())
        .arg("--pahreba")
        .arg(&world.base.0)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    wait_for("the daemon", || beating(&world.base.0));
    // `kill` of the standard library sends SIGKILL.
    pahreba.kill().unwrap();
    pahreba.wait().unwrap();
    wait_for("the end of the daemon", || !beating(&world.base.0));
}

fn boxed_descriptors_stay_flat() {
    let world = World::new();
    let run = world.run(&["provider.test"]);
    run.session.wait_idle(1);
    let open = || std::fs::read_dir("/dev/fd").unwrap().count();
    let before = open();
    assert_eq!(run.ask("storm", 2), "500 tunnels");
    // Other tests of this program open a few of their own; a leak here would be a thousand.
    wait_for("the descriptors to close", || open() < before + 300);
}
