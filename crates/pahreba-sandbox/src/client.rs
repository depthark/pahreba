//! The side of the supervisor that stays in `pahreba`: start it, read its messages, keep the clock.

use std::{
    io::{self, Read, Write},
    process::{Child, ChildStdin, Command, Stdio},
    sync::{
        Arc, Condvar, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, RecvTimeoutError, Sender, SyncSender, TrySendError},
    },
    thread,
    time::{Duration, Instant},
};

use pahreba_guard::{GuestProcess, Refusal, RunEnd, RunResult, Running, StopFlag, StreamKind};

use crate::{HELPER_FLAG, frame, output::Capped, supervisor::Job};

type Messages = Receiver<(u8, Vec<u8>)>;

/// How long the supervisor may take to say hello, and to finish killing.
const PATIENCE: Duration = Duration::from_secs(10);

pub(crate) fn run(
    job: &Job,
    output_bytes: usize,
    stop: &StopFlag,
    on_output: &mut dyn FnMut(StreamKind, &[u8]),
) -> Result<RunResult, Refusal> {
    let (mut child, control, messages) = spawn().map_err(|error| setup(&error))?;
    let result = match messages.recv_timeout(PATIENCE) {
        Ok((frame::HELLO, _)) => follow(job, control, &messages, output_bytes, stop, on_output),
        _ => Err(Refusal::Setup("this program cannot supervise commands".to_owned())),
    };
    // It has nothing left to do; a stuck one must not outlive the call.
    let _ = child.kill();
    let _ = child.wait();
    result
}

fn setup(error: &io::Error) -> Refusal {
    Refusal::Setup(format!("the supervisor did not start: {error}"))
}

fn spawn() -> io::Result<(Child, ChildStdin, Messages)> {
    let mut child = Command::new(std::env::current_exe()?)
        .args([HELPER_FLAG, "supervise"])
        .env_clear()
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let (Some(control), Some(mut from)) = (child.stdin.take(), child.stdout.take()) else {
        return Err(io::Error::other("no pipes"));
    };
    let (send, receive) = mpsc::sync_channel(16);
    thread::spawn(move || {
        while let Ok(message) = frame::read(&mut from) {
            if send.send(message).is_err() {
                break;
            }
        }
    });
    Ok((child, control, receive))
}

fn follow(
    job: &Job,
    mut control: ChildStdin,
    messages: &Messages,
    output_bytes: usize,
    stop: &StopFlag,
    on_output: &mut dyn FnMut(StreamKind, &[u8]),
) -> Result<RunResult, Refusal> {
    let mut line = serde_json::to_vec(job).map_err(|error| Refusal::Setup(error.to_string()))?;
    line.push(b'\n');
    control.write_all(&line).map_err(|error| setup(&error))?;
    // Only commands come here, and they all have a wall clock.
    let deadline = Instant::now() + Duration::from_millis(job.wall_ms.unwrap_or_default());
    // Dropping the control pipe is how the command is killed, also on a panic of `on_output`.
    let mut control = Some(control);
    let mut killed: Option<(RunEnd, Instant)> = None;
    let mut output = Capped::new(output_bytes);
    let code = loop {
        if killed.is_none() {
            let why = if stop.is_stopped() {
                Some(RunEnd::Stopped)
            } else {
                (Instant::now() >= deadline).then_some(RunEnd::TimedOut)
            };
            if let Some(why) = why {
                control = None;
                killed = Some((why, Instant::now() + PATIENCE));
            }
        }
        if killed.is_some_and(|(_, give_up)| Instant::now() >= give_up) {
            break None;
        }
        match messages.recv_timeout(Duration::from_millis(10)) {
            Ok((frame::STDOUT, data)) => output.push(StreamKind::Stdout, &data, on_output),
            Ok((frame::STDERR, data)) => output.push(StreamKind::Stderr, &data, on_output),
            Ok((frame::EXIT, data)) => break data.try_into().ok().map(i32::from_le_bytes),
            Ok((frame::REFUSED, why)) => {
                return Err(Refusal::NotAllowed(String::from_utf8_lossy(&why).into_owned()));
            }
            Ok(_) | Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break None,
        }
    };
    drop(control);
    if code.is_none() {
        // The supervisor is gone or stuck, so its work is done here.
        #[cfg(target_os = "macos")]
        crate::sweep::kill(&job.marker);
    }
    let end = killed.map_or(RunEnd::Exited(code.unwrap_or(128 + 9)), |(why, _)| why);
    Ok(RunResult { end, dropped_bytes: output.finish(on_output) })
}

/// Starts a guest. `keep` holds its job, and its proxy and temporary files for as long as it runs.
pub(crate) fn start<K: Send + 'static>(keep: Box<K>, job: impl Fn(&K) -> &Job) -> Result<Running, Refusal> {
    let (child, control, messages) = spawn().map_err(|error| setup(&error))?;
    let control = Arc::new(Mutex::new(Some(control)));
    let shared = Arc::new(Shared::default());
    let marker = job(&keep).marker.clone();
    let line = serde_json::to_vec(job(&keep)).map_err(|error| Refusal::Setup(error.to_string()));
    let mut held = Held { control: Arc::clone(&control), child, shared: Arc::clone(&shared), marker, keep: None };
    // From here on `held` is dropped on every way out, which kills what was started.
    let mut line = line?;
    line.push(b'\n');
    match messages.recv_timeout(PATIENCE) {
        Ok((frame::HELLO, _)) => {}
        _ => return Err(Refusal::Setup("this program cannot supervise commands".to_owned())),
    }
    if let Some(control) = control.lock().map_err(|_| Refusal::Setup("lock".to_owned()))?.as_mut() {
        control.write_all(&line).map_err(|error| setup(&error))?;
    }
    held.keep = Some(keep);
    let (output, stdout) = mpsc::sync_channel(64);
    let (started, running) = mpsc::channel();
    thread::spawn(move || pump(&messages, &output, &started, &shared));
    match running.recv_timeout(PATIENCE) {
        Ok(Ok(())) => {}
        Ok(Err(why)) => return Err(Refusal::NotAllowed(why)),
        Err(_) => return Err(Refusal::Setup("the agent did not start in time".to_owned())),
    }
    let output = Output { from: stdout, rest: Vec::new(), at: 0 };
    Ok(Running::new(Box::new(Input(control)), Box::new(output), Box::new(held)))
}

/// What the thread that reads the supervisor tells the others.
#[derive(Default)]
struct Shared {
    stopping: AtomicBool,
    end: Mutex<Option<RunEnd>>,
    changed: Condvar,
}

impl Shared {
    fn wait(&self, limit: Duration) -> Option<RunEnd> {
        let end = self.end.lock().ok()?;
        let (end, _) = self.changed.wait_timeout_while(end, limit, |end| end.is_none()).ok()?;
        *end
    }
}

/// Passes output on until the guest has ended. While it is being stopped, output is thrown away,
/// so that nothing waits for a reader that will not come.
fn pump(messages: &Messages, output: &SyncSender<Vec<u8>>, started: &Sender<Result<(), String>>, shared: &Shared) {
    let mut code = None;
    while let Ok((kind, data)) = messages.recv() {
        match kind {
            frame::STDOUT => forward(output, data, &shared.stopping),
            // Nobody listens once the start is over.
            frame::RUNNING => drop(started.send(Ok(()))),
            frame::REFUSED => drop(started.send(Err(String::from_utf8_lossy(&data).into_owned()))),
            frame::EXIT => {
                code = data.try_into().ok().map(i32::from_le_bytes);
                break;
            }
            _ => {}
        }
    }
    let end =
        if shared.stopping.load(Ordering::SeqCst) { RunEnd::Stopped } else { RunEnd::Exited(code.unwrap_or(128 + 9)) };
    if let Ok(mut slot) = shared.end.lock() {
        *slot = Some(end);
        shared.changed.notify_all();
    }
}

fn forward(output: &SyncSender<Vec<u8>>, mut data: Vec<u8>, stopping: &AtomicBool) {
    while let Err(TrySendError::Full(back)) = output.try_send(data) {
        if stopping.load(Ordering::SeqCst) {
            return;
        }
        data = back;
        thread::sleep(Duration::from_millis(2));
    }
}

type Control = Arc<Mutex<Option<ChildStdin>>>;

/// The guest's standard input, as frames on the control pipe. The supervisor always reads them,
/// so a write does not wait for the guest.
struct Input(Control);

impl Input {
    fn frame(&self, kind: u8, data: &[u8]) -> io::Result<()> {
        let mut control = self.0.lock().map_err(|_| io::Error::other("lock"))?;
        let control = control.as_mut().ok_or(io::ErrorKind::BrokenPipe)?;
        frame::write(control, kind, data)
    }
}

impl Write for Input {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        let part = data.get(..frame::MAX).unwrap_or(data);
        self.frame(frame::STDIN, part)?;
        Ok(part.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Drop for Input {
    fn drop(&mut self) {
        // It fails when the guest is already gone, which closes its input too.
        let _ = self.frame(frame::STDIN_END, b"");
    }
}

struct Output {
    from: Receiver<Vec<u8>>,
    rest: Vec<u8>,
    at: usize,
}

impl Read for Output {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        if self.at >= self.rest.len() {
            let Ok(next) = self.from.recv() else { return Ok(0) };
            (self.rest, self.at) = (next, 0);
        }
        let waiting = self.rest.get(self.at..).unwrap_or_default();
        let count = waiting.len().min(into.len());
        if let (Some(to), Some(from)) = (into.get_mut(..count), waiting.get(..count)) {
            to.copy_from_slice(from);
        }
        self.at += count;
        Ok(count)
    }
}

struct Held {
    control: Control,
    child: Child,
    shared: Arc<Shared>,
    marker: String,
    keep: Option<Box<dyn Send>>,
}

impl GuestProcess for Held {
    fn stop(&mut self) {
        if self.control.lock().map(|control| control.is_none()).unwrap_or(false) {
            return;
        }
        self.shared.stopping.store(true, Ordering::SeqCst);
        // The end of the control pipe is the order to kill.
        if let Ok(mut control) = self.control.lock() {
            *control = None;
        }
        // Without `keep` the job never reached the supervisor, so there is nothing to wait for.
        if self.keep.is_some() && self.shared.wait(PATIENCE).is_none() {
            // The supervisor is stuck, so its work is done here.
            #[cfg(target_os = "macos")]
            crate::sweep::kill(&self.marker);
            #[cfg(not(target_os = "macos"))]
            let _ = &self.marker;
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
        // Only now: the proxy and the temporary files of the guest.
        self.keep = None;
    }

    fn wait(&mut self, limit: Duration) -> Option<RunEnd> {
        self.shared.wait(limit)
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        self.stop();
    }
}
