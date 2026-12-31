//! The process between `pahreba` and the sandbox. It starts the isolation tool, passes the output
//! on, and kills everything when the command ends, when the control pipe closes (stop, timeout or
//! a dead `pahreba`) and when the wall clock runs out.
#![allow(unsafe_code)]

use std::{
    ffi::OsString,
    fs,
    io::{self, BufRead, Read, Seek, Write},
    os::{
        fd::AsRawFd,
        unix::process::{CommandExt, ExitStatusExt},
    },
    path::PathBuf,
    process::{Child, ChildStdin, Command, ExitCode, ExitStatus, Stdio},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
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

/// What to start. Sent by `pahreba` as one line of JSON.
#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct Job {
    pub(crate) program: PathBuf,
    pub(crate) args: Vec<OsString>,
    /// Arguments handed over on standard input (`bwrap --args 0`), which may be many. A guest
    /// needs its standard input itself, so for it they go through another descriptor.
    pub(crate) input: Vec<u8>,
    /// A guest: the control pipe carries its input as `STDIN` frames.
    pub(crate) interactive: bool,
    pub(crate) env: Vec<(String, String)>,
    pub(crate) cwd: PathBuf,
    /// `None` for a guest, which runs until it is stopped.
    pub(crate) wall_ms: Option<u64>,
    /// macOS: the name that marks the processes of this run.
    pub(crate) marker: String,
    /// Mount points made for this run, removed afterwards if still as made.
    pub(crate) placeholders: Vec<PathBuf>,
}

type Out = Arc<Mutex<io::Stdout>>;

/// Input that a guest has not taken yet. One that takes none any more is broken and is killed,
/// so that reading the control pipe never stops: its end is the order to kill.
const MAX_WAITING: usize = 16 * 1024 * 1024;

/// Input for a guest; `None` closes it.
type Feed = mpsc::Receiver<Option<Vec<u8>>>;

fn send(out: &Out, kind: u8, data: &[u8]) -> bool {
    out.lock().is_ok_and(|mut out| frame::write(&mut *out, kind, data).is_ok())
}

/// The user that runs `pahreba`, whose number names the folder of sockets under `/tmp`.
pub(crate) fn user() -> u32 {
    // SAFETY: `geteuid` takes nothing and cannot fail.
    unsafe { libc::geteuid() }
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
    let waiting = Arc::new(AtomicUsize::new(0));
    let taken = Arc::clone(&waiting);
    let (to_guest, feed) = mpsc::channel();
    let interactive = job.interactive;
    thread::spawn(move || {
        if interactive {
            read_input(&mut control, &to_guest, &waiting);
        } else {
            // Nothing more is ever written; the end of the pipe is the order to kill.
            let _ = control.read_to_end(&mut Vec::new());
        }
        flag.store(true, Ordering::SeqCst);
    });
    supervise(&job, &out, &gone, feed, taken);
    ExitCode::SUCCESS
}

/// Returns at the end of the control pipe, or when the guest is too far behind.
fn read_input(control: &mut dyn Read, to_guest: &mpsc::Sender<Option<Vec<u8>>>, waiting: &AtomicUsize) {
    while let Ok((kind, data)) = frame::read(control) {
        let message = match kind {
            frame::STDIN => Some(data),
            frame::STDIN_END => None,
            _ => return,
        };
        let size = message.as_ref().map_or(0, Vec::len);
        if waiting.fetch_add(size, Ordering::SeqCst) + size > MAX_WAITING {
            return;
        }
        // The writer is gone when the guest closed its input, which is its own business.
        let _ = to_guest.send(message);
    }
}

fn write_input(mut to: ChildStdin, feed: &Feed, waiting: &AtomicUsize) {
    while let Ok(Some(data)) = feed.recv() {
        if to.write_all(&data).and_then(|()| to.flush()).is_err() {
            return;
        }
        waiting.fetch_sub(data.len(), Ordering::SeqCst);
    }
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

fn supervise(job: &Job, out: &Out, gone: &AtomicBool, feed: Feed, waiting: Arc<AtomicUsize>) {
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
    if job.interactive
        && let Some(stdin) = child.stdin.take()
    {
        thread::spawn(move || write_input(stdin, &feed, &waiting));
    }
    let (done, readers) = mpsc::channel();
    let started = Arc::new(AtomicBool::new(false));
    let noise = Arc::new(Mutex::new(Vec::new()));
    if let Some(stdout) = child.stdout.take() {
        pass_on(stdout, Arc::clone(out), done.clone(), None);
    }
    if let Some(stderr) = child.stderr.take() {
        pass_on(stderr, Arc::clone(out), done, Some((Arc::clone(&started), Arc::clone(&noise))));
    }
    // A second longer than the clock of `pahreba`, which decides what a timeout is.
    let deadline = job.wall_ms.map(|ms| Instant::now() + Duration::from_millis(ms) + Duration::from_secs(1));
    let mut status = None;
    while status.is_none() {
        // SAFETY: as above.
        let orphaned = unsafe { libc::getppid() } != parent;
        if gone.load(Ordering::SeqCst) || orphaned || deadline.is_some_and(|deadline| Instant::now() >= deadline) {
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
    // Kept open until the program has started.
    let arguments = if job.interactive && !job.input.is_empty() { Some(arguments_file(&job.input)?) } else { None };
    let descriptor = arguments.as_ref().map(AsRawFd::as_raw_fd);
    if let Some(descriptor) = descriptor {
        command.arg("--args").arg(descriptor.to_string());
    }
    let piped = job.interactive || !job.input.is_empty();
    command
        .args(&job.args)
        .env_clear()
        .envs(job.env.iter().map(|(name, value)| (name, value)))
        .current_dir(&job.cwd)
        .stdin(if piped { Stdio::piped() } else { Stdio::null() })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    // SAFETY: `setsid` and `fcntl` are async-signal-safe and touch no memory of the parent.
    unsafe {
        command.pre_exec(move || {
            libc::setsid();
            if let Some(descriptor) = descriptor {
                libc::fcntl(descriptor, libc::F_SETFD, 0);
            }
            Ok(())
        });
    }
    let mut child = command.spawn()?;
    if !job.interactive
        && let Some(mut stdin) = child.stdin.take()
    {
        stdin.write_all(&job.input)?;
    }
    Ok(child)
}

/// An unnamed file, which cannot block the writer as a pipe would.
fn arguments_file(input: &[u8]) -> io::Result<fs::File> {
    let mut file = tempfile::tempfile()?;
    file.write_all(input)?;
    file.rewind()?;
    Ok(file)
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
                send(&out, frame::RUNNING, b"");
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

/// Removes the mount points made for this run. Only empty folders can go this way, never content.
fn tidy(job: &Job) {
    for path in job.placeholders.iter().rev() {
        let _ = fs::remove_dir(path);
    }
}

fn code(status: Option<ExitStatus>) -> i32 {
    status.and_then(|status| status.code().or_else(|| status.signal().map(|signal| 128 + signal))).unwrap_or(128 + 9)
}
