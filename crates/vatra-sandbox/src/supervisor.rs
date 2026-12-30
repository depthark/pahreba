//! The process between `vatra` and the sandbox. It starts the isolation tool, passes the output
//! on, and kills everything when the command ends, when the control pipe closes (stop, timeout or
//! a dead `vatra`) and when the wall clock runs out.
#![allow(unsafe_code)]

use std::{
    ffi::OsString,
    fs,
    io::{self, BufRead, Read, Write},
    os::unix::process::{CommandExt, ExitStatusExt},
    path::PathBuf,
    process::{Child, Command, ExitCode, ExitStatus, Stdio},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};

use serde::{Deserialize, Serialize};

use crate::frame;

/// Written to stderr by the shell inside the sandbox just before the command: everything before
/// it comes from the isolation tool, and without it nothing was started.
pub(crate) const STARTED: u8 = 0x1e;

/// The content of the `commondir` placeholder on Linux.
pub(crate) const THIS_FOLDER: &[u8] = b".\n";

/// What to start. Sent by `vatra` as one line of JSON.
#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct Job {
    pub(crate) program: PathBuf,
    pub(crate) args: Vec<OsString>,
    /// Arguments handed over on standard input (`bwrap --args 0`), which may be many.
    pub(crate) input: Vec<u8>,
    pub(crate) env: Vec<(String, String)>,
    pub(crate) cwd: PathBuf,
    pub(crate) wall_ms: u64,
    /// macOS: the name that marks the processes of this run.
    pub(crate) marker: String,
    /// Mount points made for this run, removed afterwards if still as made.
    pub(crate) placeholders: Vec<PathBuf>,
}

type Out = Arc<Mutex<io::Stdout>>;

fn send(out: &Out, kind: u8, data: &[u8]) -> bool {
    out.lock().is_ok_and(|mut out| frame::write(&mut *out, kind, data).is_ok())
}

pub(crate) fn main() -> ExitCode {
    detach();
    let out: Out = Arc::new(Mutex::new(io::stdout()));
    if !send(&out, frame::HELLO, b"") {
        return ExitCode::FAILURE;
    }
    let mut control = io::BufReader::new(io::stdin());
    let mut line = String::new();
    let job = control.read_line(&mut line).ok().and_then(|_| serde_json::from_str::<Job>(&line).ok());
    let Some(job) = job else {
        send(&out, frame::REFUSED, b"the supervisor got no job");
        return ExitCode::FAILURE;
    };
    let gone = Arc::new(AtomicBool::new(false));
    let flag = Arc::clone(&gone);
    thread::spawn(move || {
        // Nothing more is ever written; the end of the pipe is the order to kill.
        let _ = control.read_to_end(&mut Vec::new());
        flag.store(true, Ordering::SeqCst);
    });
    supervise(&job, &out, &gone);
    ExitCode::SUCCESS
}

/// No terminal, no descriptors of the caller and, on Linux, every orphan of the sandbox becomes
/// a child of this process so that its death can be waited for.
fn detach() {
    // SAFETY: `setsid` takes no arguments. It fails only for a group leader, which a freshly
    // spawned child is not; then the terminal is already out of reach or the next one is.
    unsafe { libc::setsid() };
    if let Ok(entries) = fs::read_dir("/dev/fd") {
        let open: Vec<i32> = entries.flatten().filter_map(|entry| entry.file_name().to_str()?.parse().ok()).collect();
        for descriptor in open.into_iter().filter(|descriptor| *descriptor > 2) {
            // SAFETY: setting a flag on a number is harmless, also when it is not open any more.
            unsafe { libc::fcntl(descriptor, libc::F_SETFD, libc::FD_CLOEXEC) };
        }
    }
    #[cfg(target_os = "linux")]
    // SAFETY: an option of this process with integer arguments only.
    unsafe {
        libc::prctl(libc::PR_SET_CHILD_SUBREAPER, 1, 0, 0, 0);
    }
}

fn supervise(job: &Job, out: &Out, gone: &AtomicBool) {
    // SAFETY: `getppid` cannot fail.
    let parent = unsafe { libc::getppid() };
    let mut child = match start(job) {
        Ok(child) => child,
        Err(error) => {
            tidy(job);
            send(out, frame::REFUSED, format!("{}: {error}", job.program.display()).as_bytes());
            return;
        }
    };
    let (done, readers) = mpsc::channel();
    let started = Arc::new(AtomicBool::new(false));
    let noise = Arc::new(Mutex::new(Vec::new()));
    if let Some(stdout) = child.stdout.take() {
        pass_on(stdout, Arc::clone(out), done.clone(), None);
    }
    if let Some(stderr) = child.stderr.take() {
        pass_on(stderr, Arc::clone(out), done, Some((Arc::clone(&started), Arc::clone(&noise))));
    }
    // A second longer than the clock of `vatra`, which decides what a timeout is.
    let deadline = Instant::now() + Duration::from_millis(job.wall_ms) + Duration::from_secs(1);
    let mut status = None;
    while status.is_none() {
        // SAFETY: as above.
        let orphaned = unsafe { libc::getppid() } != parent;
        if gone.load(Ordering::SeqCst) || orphaned || Instant::now() >= deadline {
            break;
        }
        status = child.try_wait().ok().flatten();
        thread::sleep(Duration::from_millis(1));
    }
    let status = kill_tree(job, &mut child, status);
    tidy(job);
    // Both pipes close once nothing of the command is alive.
    for _ in 0..2 {
        let _ = readers.recv_timeout(Duration::from_secs(2));
    }
    if started.load(Ordering::SeqCst) {
        send(out, frame::EXIT, &code(status).to_le_bytes());
    } else {
        let text = noise.lock().map(|noise| String::from_utf8_lossy(&noise).trim().to_owned()).unwrap_or_default();
        send(out, frame::REFUSED, text.as_bytes());
    }
}

fn start(job: &Job) -> io::Result<Child> {
    let mut command = Command::new(&job.program);
    command
        .args(&job.args)
        .env_clear()
        .envs(job.env.iter().map(|(name, value)| (name, value)))
        .current_dir(&job.cwd)
        .stdin(if job.input.is_empty() { Stdio::null() } else { Stdio::piped() })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    // SAFETY: `setsid` is async-signal-safe and touches no memory of the parent.
    unsafe {
        command.pre_exec(|| {
            libc::setsid();
            Ok(())
        });
    }
    let mut child = command.spawn()?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin.write_all(&job.input)?;
    }
    Ok(child)
}

type Started = (Arc<AtomicBool>, Arc<Mutex<Vec<u8>>>);

/// `started` is given for stderr only: bytes before the marker are kept as the reason of a refusal.
fn pass_on(mut from: impl Read + Send + 'static, out: Out, done: mpsc::Sender<()>, started: Option<Started>) {
    thread::spawn(move || {
        let kind = if started.is_some() { frame::STDERR } else { frame::STDOUT };
        let mut waiting = started;
        let mut buffer = vec![0; 32 * 1024];
        while let Ok(read @ 1..) = from.read(&mut buffer) {
            let mut data = buffer.get(..read).unwrap_or_default();
            if let Some((flag, noise)) = &waiting {
                let marker = data.iter().position(|byte| *byte == STARTED);
                if let Ok(mut noise) = noise.lock() {
                    let room = 2000_usize.saturating_sub(noise.len());
                    let before = data.get(..marker.unwrap_or(data.len())).unwrap_or_default();
                    noise.extend_from_slice(before.get(..room).unwrap_or(before));
                }
                let Some(at) = marker else { continue };
                flag.store(true, Ordering::SeqCst);
                data = data.get(at + 1..).unwrap_or_default();
                waiting = None;
            }
            if !data.is_empty() && !send(&out, kind, data) {
                break;
            }
        }
        let _ = done.send(());
    });
}

/// Returns only when no process of the command is alive.
fn kill_tree(job: &Job, child: &mut Child, status: Option<ExitStatus>) -> Option<ExitStatus> {
    let status = status.or_else(|| {
        // The whole group first; on Linux the death of `bwrap` ends its PID namespace.
        if let Ok(group) = i32::try_from(child.id()) {
            // SAFETY: a signal to the group this process just created.
            unsafe { libc::killpg(group, libc::SIGKILL) };
        }
        let _ = child.kill();
        child.wait().ok()
    });
    #[cfg(target_os = "macos")]
    crate::sweep::kill(&job.marker);
    #[cfg(target_os = "linux")]
    {
        let _ = &job.marker;
        reap_all();
    }
    status
}

/// As a subreaper this process inherits the init of the PID namespace; the kernel lets that init
/// die only after every process in the namespace is gone.
#[cfg(target_os = "linux")]
fn reap_all() {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        // SAFETY: a null status pointer is allowed.
        let reaped = unsafe { libc::waitpid(-1, std::ptr::null_mut(), libc::WNOHANG) };
        if reaped < 0 || Instant::now() >= deadline {
            return;
        }
        if reaped == 0 {
            thread::sleep(Duration::from_millis(1));
        }
    }
}

fn tidy(job: &Job) {
    for path in job.placeholders.iter().rev() {
        let Ok(meta) = path.symlink_metadata() else { continue };
        // Only what is still as it was made: never remove content.
        let untouched = || {
            meta.len() == 0
                || meta.len() == THIS_FOLDER.len() as u64 && fs::read(path).is_ok_and(|text| text == THIS_FOLDER)
        };
        if meta.is_dir() {
            let _ = fs::remove_dir(path);
        } else if untouched() {
            let _ = fs::remove_file(path);
        }
    }
}

fn code(status: Option<ExitStatus>) -> i32 {
    status.and_then(|status| status.code().or_else(|| status.signal().map(|signal| 128 + signal))).unwrap_or(128 + 9)
}
