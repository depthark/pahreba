//! The side of the supervisor that stays in `vatra`: start it, read its messages, keep the clock.

use std::{
    io::{self, Write},
    process::{Child, ChildStdin, Command, Stdio},
    sync::mpsc::{self, Receiver, RecvTimeoutError},
    thread,
    time::{Duration, Instant},
};

use vatra_guard::{Refusal, RunEnd, RunResult, StopFlag, StreamKind};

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
    let deadline = Instant::now() + Duration::from_millis(job.wall_ms);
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
