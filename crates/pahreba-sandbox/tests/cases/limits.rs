//! Acceptance tests 5, 6, 7, 10 and 11: the end of a command, refusals, cost and real tools.

use std::{
    fs,
    path::Path,
    process::{Command, ExitCode},
    time::{Duration, Instant},
};

use pahreba_contracts::NetRequest;
use pahreba_guard::{RunEnd, RunEnvironment, StopFlag};

use super::{Case, Fixture, Ran, beating, policy, run_in, tool_path, try_run, wait_for};

pub const CASES: &[Case] = &[
    ("daemons_end_with_the_command", daemons_end_with_the_command),
    ("nothing_survives_the_death_of_pahreba", nothing_survives_the_death_of_pahreba),
    ("output_is_capped_at_head_and_tail", output_is_capped_at_head_and_tail),
    ("wall_clock_and_stop_end_the_command", wall_clock_and_stop_end_the_command),
    ("exit_codes_are_passed_on", exit_codes_are_passed_on),
    #[cfg(debug_assertions)]
    ("without_isolation_nothing_starts", without_isolation_nothing_starts),
    ("start_up_is_cheap", start_up_is_cheap),
    ("an_offline_build_works", an_offline_build_works),
];

/// Leaves a daemon behind and waits until it works.
const DAEMON: &str = "\"$TOOL\" __tool daemon . ; while [ ! -s beat ]; do sleep 0.02; done";

fn daemons_end_with_the_command() {
    let control = Fixture::new();
    assert!(control.control(DAEMON).ok());
    assert!(beating(&control.workspace()), "control: the daemon should outlive its command");
    control.write("stop", "");

    let fixture = Fixture::new();
    let ran = fixture.run(DAEMON);
    assert!(ran.ok(), "{ran:?}");
    assert!(!beating(&fixture.workspace()), "alive after the end");

    let fixture = Fixture::new();
    let mut environment = fixture.environment();
    environment.limits.wall = Duration::from_secs(2);
    let ran =
        run_in(&*pahreba_sandbox::system(), &policy(&format!("{DAEMON}; sleep 60"), &environment, NetRequest::Closed));
    assert_eq!(ran.end, RunEnd::TimedOut);
    assert!(wait_for(&fixture.workspace().join("beat")));
    assert!(!beating(&fixture.workspace()), "alive after the timeout");

    let fixture = Fixture::new();
    let stop = StopFlag::default();
    let stopper = stop.clone();
    let beat = fixture.workspace().join("beat");
    let waiting = std::thread::spawn(move || {
        assert!(wait_for(&beat));
        stopper.stop();
        Instant::now()
    });
    let policy = policy(&format!("{DAEMON}; sleep 60"), &fixture.environment(), NetRequest::Closed);
    let (result, _) = try_run(&*pahreba_sandbox::system(), &policy, &stop).unwrap();
    let since = waiting.join().unwrap().elapsed();
    assert_eq!(result.end, RunEnd::Stopped);
    assert!(since < Duration::from_secs(1), "{since:?}");
    assert!(!beating(&fixture.workspace()), "alive after the stop");
}

/// `__pahreba`: this program in the role of `pahreba`, running a command with a daemon until killed.
pub fn pahreba_to_be_killed(base: &Path) -> ExitCode {
    let fixture = Fixture::new();
    fs::write(base, fixture.workspace().to_str().unwrap()).unwrap();
    let script = "\"$TOOL\" __tool daemon . ; sleep 60";
    fixture.run(script);
    ExitCode::SUCCESS
}

fn nothing_survives_the_death_of_pahreba() {
    let note = Fixture::new();
    // Control: killing a parent without a sandbox leaves its daemon running.
    let control = Fixture::new();
    let mut plain = Command::new("/bin/sh")
        .args(["-c", "\"$0\" __tool daemon . ; sleep 30", tool_path().to_str().unwrap()])
        .current_dir(control.workspace())
        .spawn()
        .unwrap();
    assert!(wait_for(&control.workspace().join("beat")));
    plain.kill().unwrap();
    plain.wait().unwrap();
    assert!(beating(&control.workspace()), "control");
    control.write("stop", "");

    let told = note.outside().join("workspace");
    let mut pahreba = Command::new(std::env::current_exe().unwrap()).arg("__pahreba").arg(&told).spawn().unwrap();
    assert!(wait_for(&told));
    std::thread::sleep(Duration::from_millis(100));
    let workspace = std::path::PathBuf::from(fs::read_to_string(&told).unwrap());
    assert!(wait_for(&workspace.join("beat")));
    assert!(beating(&workspace));
    // SIGKILL: no code of `pahreba` runs after it.
    pahreba.kill().unwrap();
    pahreba.wait().unwrap();
    std::thread::sleep(Duration::from_millis(500));
    assert!(!beating(&workspace), "alive after kill -9");
    let _ = fs::remove_dir_all(workspace.parent().unwrap());
}

fn run(script: &str, environment: &RunEnvironment) -> Ran {
    run_in(&*pahreba_sandbox::system(), &policy(script, environment, NetRequest::Closed))
}

fn output_is_capped_at_head_and_tail() {
    let fixture = Fixture::new();
    let mut environment = fixture.environment();
    environment.limits.output_bytes = 1000;
    let ran = run("echo first; head -c 1000000 /dev/zero | tr '\\0' a; echo last", &environment);
    assert_eq!(ran.text.len(), 1000);
    assert!(ran.text.starts_with("first\n") && ran.text.ends_with("last\n"), "{ran:?}");
    assert_eq!(ran.dropped, 6 + 1_000_000 + 5 - 1000);

    environment.limits.wall = Duration::from_secs(1);
    let started = Instant::now();
    let ran = run("yes", &environment);
    assert_eq!(ran.end, RunEnd::TimedOut);
    assert!(ran.text.len() <= 1000 && ran.dropped > 0, "{}", ran.dropped);
    assert!(started.elapsed() < Duration::from_secs(4), "{:?}", started.elapsed());
}

fn wall_clock_and_stop_end_the_command() {
    let fixture = Fixture::new();
    let mut environment = fixture.environment();
    environment.limits.wall = Duration::from_millis(300);
    let started = Instant::now();
    let ran = run_in(&*pahreba_sandbox::system(), &policy("sleep 999", &environment, NetRequest::Closed));
    assert_eq!(ran.end, RunEnd::TimedOut);
    assert!(started.elapsed() < Duration::from_secs(3));

    let stop = StopFlag::default();
    stop.stop();
    let policy = policy("touch ran", &fixture.environment(), NetRequest::Closed);
    let (result, _) = try_run(&*pahreba_sandbox::system(), &policy, &stop).unwrap();
    assert_eq!(result.end, RunEnd::Stopped);
    assert!(!fixture.workspace().join("ran").exists(), "started although stopped");
}

fn exit_codes_are_passed_on() {
    let fixture = Fixture::new();
    assert_eq!(fixture.run("exit 7").end, RunEnd::Exited(7));
    assert_eq!(fixture.run("kill -TERM $$").end, RunEnd::Exited(143));
    assert_eq!(fixture.run("if then").end, RunEnd::Exited(2), "a syntax error is the command's own failure");
    let ran = fixture.run("echo out; echo err >&2; cat");
    assert!(ran.ok() && ran.text.contains("out\n") && ran.text.contains("err\n"), "{ran:?}");
}

#[cfg(debug_assertions)]
fn without_isolation_nothing_starts() {
    use std::os::unix::fs::PermissionsExt;

    use pahreba_guard::Refusal;

    let fixture = Fixture::new();
    let fake = |name: &str, body: &str| {
        let path = fixture.outside().join(name);
        fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
        path
    };
    let tools = [
        ("missing", fixture.outside().join("nowhere")),
        ("blocked", fake("blocked", "echo 'No permissions to create new namespace' >&2; exit 1")),
        ("broken profile", fake("broken", "echo 'invalid profile' >&2; exit 65")),
        ("silent success", fake("silent", "exit 0")),
    ];
    for (name, tool) in tools {
        let sandbox = pahreba_sandbox::testing::system(Some(tool), None);
        let policy = policy("touch ran", &fixture.environment(), NetRequest::Closed);
        for refusal in [sandbox.probe().err(), try_run(&*sandbox, &policy, &StopFlag::default()).err()] {
            match (name, refusal) {
                ("missing", Some(Refusal::MissingHelper(_))) => {}
                ("blocked", Some(Refusal::NotAllowed(why))) => assert!(why.contains("namespace"), "{why}"),
                ("broken profile", Some(Refusal::NotAllowed(why))) => assert!(why.contains("profile"), "{why}"),
                ("silent success", Some(Refusal::NotAllowed(_))) => {}
                (_, other) => panic!("{name}: {other:?}"),
            }
        }
        assert!(!fixture.workspace().join("ran").exists(), "{name}: the command ran");
    }
    // Control: the same command runs with the real tool.
    assert!(fixture.run("touch ran").ok());
    assert!(fixture.workspace().join("ran").exists());
}

/// `__probe`: says why this system refuses, and shows that the command did not run. Used where
/// isolation is blocked on purpose (a container with the default profile).
pub fn report_refusal(folder: &Path) -> ExitCode {
    let fixture = Fixture::new();
    let sandbox = pahreba_sandbox::system();
    let policy = policy("touch ran", &fixture.environment(), NetRequest::Closed);
    let probe = sandbox.probe();
    let run = try_run(&*sandbox, &policy, &StopFlag::default()).map(|(result, _)| result);
    let ran = fixture.workspace().join("ran").exists();
    fs::write(folder, format!("probe: {probe:?}\nrun: {run:?}\ncommand ran: {ran}\n")).unwrap();
    ExitCode::SUCCESS
}

fn start_up_is_cheap() {
    let fixture = Fixture::new();
    pahreba_sandbox::system().probe().unwrap();
    let measure = |run: &dyn Fn()| {
        let mut times: Vec<Duration> = (0..40)
            .map(|_| {
                let started = Instant::now();
                run();
                started.elapsed()
            })
            .collect();
        times.sort();
        (times[20], times[38])
    };
    let bare = measure(&|| assert!(Command::new("/bin/sh").args(["-c", "true"]).status().unwrap().success()));
    let sandboxed = measure(&|| assert!(fixture.run("true").ok()));
    let probe = measure(&|| pahreba_sandbox::system().probe().unwrap());
    println!("start-up median/p95: bare {bare:?}, sandboxed {sandboxed:?}, cached probe {probe:?}");
    // A loaded machine slows both, so the bound follows the bare shell.
    let limit = Duration::from_millis(100).max(bare.0 * 8);
    assert!(sandboxed.0.saturating_sub(bare.0) < limit, "{sandboxed:?} against {bare:?}");
}

fn an_offline_build_works() {
    let fixture = Fixture::new();
    fixture
        .write("Cargo.toml", "[package]\nname = \"fixture\"\nversion = \"0.0.0\"\nedition = \"2024\"\n[workspace]\n");
    fixture.write("src/lib.rs", "#[test]\nfn adds() {\n    assert_eq!(1 + 1, 2);\n}\n");
    let mut environment = fixture.environment();
    environment.limits.wall = Duration::from_secs(120);
    let home = fixture.scratch().join("cargo").to_string_lossy().into_owned();
    environment.env.push(("CARGO_HOME".to_owned(), home));
    // Rust from rustup lives in the home folder, which the core opens for reading.
    if let Some(home) = std::env::home_dir() {
        let rustup = std::env::var("RUSTUP_HOME").map_or_else(|_| home.join(".rustup"), Into::into);
        let folders = [home.join(".cargo"), rustup.clone()];
        // The one that built this test.
        let cargo = std::path::Path::new(env!("CARGO")).parent().unwrap();
        for (_, value) in environment.env.iter_mut().filter(|(name, _)| name == "PATH") {
            *value = format!("{}:{value}", cargo.display());
        }
        environment.read_only.extend(folders.into_iter().filter(|folder| folder.is_dir()));
        environment.env.push(("RUSTUP_HOME".to_owned(), rustup.to_string_lossy().into_owned()));
    }
    let script = "cargo test --offline 2>&1";
    let ran = run_in(&*pahreba_sandbox::system(), &policy(script, &environment, NetRequest::Closed));
    // Computers of CI differ in how Rust is installed, so a failure says where it is.
    let look = "command -v cargo rustup; echo $PATH; ls -ld $(command -v cargo) ~/.cargo ~/.cargo/bin/* ~/.rustup";
    let place = || std::process::Command::new("/bin/sh").args(["-c", look]).output().unwrap().stdout;
    assert!(
        ran.ok() && ran.text.contains("1 passed"),
        "{ran:?}\nbuilt with {}\n{}",
        env!("CARGO"),
        String::from_utf8_lossy(&place())
    );
}
