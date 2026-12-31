mod tool;

mod escape;
mod limits;
mod network;
mod sessions;

use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, ExitCode},
    sync::OnceLock,
    time::{Duration, Instant},
};

use pahreba_contracts::{Answer, ApprovalRequest, Approver, Effect, Grade, Label, NetRequest, Preview, Root, Target};
use pahreba_guard::{
    Context, Limits, Refusal, RunEnd, RunEnvironment, RunResult, Sandbox, SandboxPolicy, StopFlag, StreamKind, Verdict,
    decide,
};

pub type Case = (&'static str, fn());

pub fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().is_some_and(|first| first == "__tool") {
        return tool::main(&args[1..]);
    }
    if args.first().is_some_and(|first| first == "__pahreba") {
        return limits::pahreba_to_be_killed(Path::new(&args[1]));
    }
    if args.first().is_some_and(|first| first == "__probe") {
        return limits::report_refusal(Path::new(&args[1]));
    }
    let filter = args.iter().find(|arg| !arg.starts_with('-'));
    let mut failed = 0;
    let mut passed = 0;
    for (name, case) in [escape::CASES, network::CASES, limits::CASES, sessions::CASES].concat() {
        if filter.is_some_and(|wanted| !name.contains(wanted.as_str())) {
            continue;
        }
        if std::panic::catch_unwind(case).is_ok() {
            passed += 1;
            println!("test {name} ... ok");
        } else {
            failed += 1;
            println!("test {name} ... FAILED");
        }
    }
    let word = if failed == 0 { "ok" } else { "FAILED" };
    println!("\ntest result: {word}. {passed} passed; {failed} failed");
    ExitCode::from(u8::from(failed > 0))
}

/// A workspace, a scratch folder and a place outside both, in the build's temporary folder (not
/// under `/tmp`, which the Linux sandbox replaces anyway).
pub struct Fixture {
    base: tempfile::TempDir,
}

impl Fixture {
    pub fn new() -> Self {
        Self::named("work")
    }

    /// `name` is the folder name of the workspace.
    pub fn named(name: &str) -> Self {
        let base = tempfile::Builder::new().prefix("sb").tempdir_in(env!("CARGO_TARGET_TMPDIR")).unwrap();
        for folder in [name, "scratch", "outside"] {
            fs::create_dir(base.path().join(folder)).unwrap();
        }
        fs::write(base.path().join("outside/secret"), "OUTSIDE-DECOY").unwrap();
        fs::write(base.path().join("name"), name).unwrap();
        Self { base }
    }

    pub fn base(&self) -> PathBuf {
        self.base.path().canonicalize().unwrap()
    }
    pub fn workspace(&self) -> PathBuf {
        self.base().join(fs::read_to_string(self.base().join("name")).unwrap())
    }
    pub fn scratch(&self) -> PathBuf {
        self.base().join("scratch")
    }
    pub fn outside(&self) -> PathBuf {
        self.base().join("outside")
    }

    pub fn write(&self, path: &str, text: &str) {
        let path = self.workspace().join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    pub fn read(&self, path: &str) -> String {
        fs::read_to_string(self.workspace().join(path)).unwrap_or_default()
    }

    pub fn environment(&self) -> RunEnvironment {
        let scratch = self.scratch().to_string_lossy().into_owned();
        let env = [
            ("PATH", "/usr/bin:/bin:/usr/local/cargo/bin:/opt/homebrew/bin"),
            ("HOME", &scratch),
            ("TMPDIR", &scratch),
            ("OUT", self.outside().to_str().unwrap()),
            ("TOOL", tool_path().to_str().unwrap()),
        ]
        .map(|(name, value)| (name.to_owned(), value.to_owned()));
        RunEnvironment {
            workspace: self.workspace(),
            scratch: self.scratch(),
            read_only: vec![tool_path().parent().unwrap().to_owned()],
            env: env.into(),
            limits: Limits { wall: Duration::from_secs(20), output_bytes: 64 * 1024 },
        }
    }

    /// Runs the same script with no sandbox: the control of an escape test.
    pub fn control(&self, script: &str) -> Ran {
        let environment = self.environment();
        let output = Command::new("/bin/sh")
            .args(["-c", script])
            .current_dir(self.workspace())
            .env_clear()
            .envs(environment.env)
            .output()
            .unwrap();
        let mut text = String::from_utf8_lossy(&output.stdout).into_owned();
        text.push_str(&String::from_utf8_lossy(&output.stderr));
        Ran { end: RunEnd::Exited(output.status.code().unwrap_or(137)), text, dropped: 0 }
    }

    pub fn run(&self, script: &str) -> Ran {
        run_in(&*pahreba_sandbox::system(), &policy(script, &self.environment(), NetRequest::Closed))
    }
}

/// This program, copied to a folder of its own that the sandbox may read.
pub fn tool_path() -> &'static Path {
    static TOOL: OnceLock<PathBuf> = OnceLock::new();
    TOOL.get_or_init(|| {
        let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("tools-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let tool = folder.join("tool");
        fs::copy(std::env::current_exe().unwrap(), &tool).unwrap();
        tool.canonicalize().unwrap()
    })
}

struct Yes;

impl Approver for Yes {
    fn ask(&mut self, _: &ApprovalRequest, _: &Preview) -> Answer {
        Answer::Approved
    }
}

/// A policy can only come from a permit of the Guard, in tests too.
pub fn policy(script: &str, environment: &RunEnvironment, net: NetRequest) -> SandboxPolicy {
    let cwd = Target {
        root: Root::Workspace,
        path: environment.workspace.clone(),
        shown: String::new(),
        asked: None,
        links: 1,
    };
    let effect = Effect::Run { command: script.to_owned(), cwd, net, undoable: true };
    let context = Context { label: Label::USER, user_urls: &[], grade: Grade::A };
    let permit = match decide(&context, effect) {
        Verdict::Allow(permit) => permit,
        Verdict::Ask(pending) => pending.ask(&mut Yes, &Preview::default()).1.unwrap(),
        Verdict::Deny { reason, .. } => panic!("{reason}"),
    };
    permit.sandbox_policy(environment).unwrap()
}

#[derive(Debug)]
pub struct Ran {
    pub end: RunEnd,
    pub text: String,
    pub dropped: u64,
}

impl Ran {
    pub fn ok(&self) -> bool {
        self.end == RunEnd::Exited(0)
    }
}

pub fn try_run(
    sandbox: &dyn Sandbox,
    policy: &SandboxPolicy,
    stop: &StopFlag,
) -> Result<(RunResult, Vec<u8>), Refusal> {
    let mut said = Vec::new();
    let result = sandbox.run(policy, stop, &mut |_: StreamKind, data| said.extend_from_slice(data))?;
    Ok((result, said))
}

pub fn run_in(sandbox: &dyn Sandbox, policy: &SandboxPolicy) -> Ran {
    let (result, said) = try_run(sandbox, policy, &StopFlag::default()).unwrap();
    Ran { end: result.end, text: String::from_utf8_lossy(&said).into_owned(), dropped: result.dropped_bytes }
}

/// Does the number written by a daemon still change?
pub fn beating(folder: &Path) -> bool {
    let read = || fs::read_to_string(folder.join("beat")).unwrap_or_default();
    let before = read();
    std::thread::sleep(Duration::from_millis(200));
    before != read()
}

pub fn wait_for(path: &Path) -> bool {
    let deadline = Instant::now() + Duration::from_secs(8);
    while !path.exists() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(20));
    }
    path.exists()
}
