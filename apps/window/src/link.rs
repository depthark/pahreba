//! Asks `pahreba` for the address of the app: `pahreba app --no-browser --json`.
//!
//! The address holds a code that gives the right to approve. It is never logged and never part of an
//! error.

use std::{
    ffi::OsStr,
    io::Read,
    iter,
    path::Path,
    process::{Child, Command, Stdio},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

use tauri::Url;

use crate::{address::gateway_link, waiting::clean};

const LIMIT: Duration = Duration::from_secs(20);
/// Far more than one line of JSON.
const MAX_ANSWER: u64 = 64 * 1024;
const SILENCE: Duration = Duration::from_millis(500);

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    /// The program could not be run or did not answer in time.
    NoAnswer,
    /// What the program said, cleaned. Empty when it said nothing we understand.
    Refused(String),
}

/// The link from the answer, or why there is none.
pub fn parse(answer: &str, success: bool) -> Result<Url, Failure> {
    let mut said = String::new();
    for value in answer.lines().filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok()) {
        if success && value["type"] == "app" {
            if let Some(url) = value["link"].as_str().and_then(gateway_link) {
                return Ok(url);
            }
        } else if let Some(message) = value["message"].as_str() {
            said = clean(message, 500);
        }
    }
    Err(Failure::Refused(said))
}

/// Runs the program. `lang` is `en`, `sk` or `cs`.
pub fn ask(program: &Path, lang: &str, home: Option<&Path>, path: Option<&OsStr>) -> Result<Url, Failure> {
    let mut command = Command::new(program);
    command.args(["app", "--no-browser", "--json", "--lang", lang]);
    command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
    if let Some(home) = home {
        command.current_dir(home);
    }
    if let Some(path) = path {
        command.env("PATH", path);
    }
    let child = command.spawn().map_err(|_| Failure::NoAnswer)?;
    let (answer, success) = finish(child, LIMIT)?;
    parse(&answer, success)
}

pub(crate) fn finish(mut child: Child, limit: Duration) -> Result<(String, bool), Failure> {
    let out = child.stdout.take().ok_or(Failure::NoAnswer)?;
    let (send, pieces) = mpsc::channel();
    // Not joined: a program that the child left running can hold the output open for as long as it likes.
    thread::spawn(move || {
        let mut out = out.take(MAX_ANSWER);
        let mut piece = [0; 4096];
        while let Ok(count @ 1..) = out.read(&mut piece) {
            if send.send(piece[..count].to_vec()).is_err() {
                return;
            }
        }
    });
    let start = Instant::now();
    loop {
        if let Ok(Some(status)) = child.try_wait() {
            // What the child wrote is in the pipe already, so a short silence means that this is all.
            let next = || pieces.recv_timeout(SILENCE.min((limit + SILENCE).saturating_sub(start.elapsed()))).ok();
            let answer: Vec<u8> = iter::from_fn(next).flatten().collect();
            return Ok((String::from_utf8_lossy(&answer).into_owned(), status.success()));
        }
        if start.elapsed() > limit {
            let _ = child.kill();
            let _ = child.wait();
            return Err(Failure::NoAnswer);
        }
        thread::sleep(Duration::from_millis(30));
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, reason = "a failed step must fail the test")]
mod tests {
    use super::*;

    const LINK: &str = r#"{"link":"http://127.0.0.1:5123/#pair=0f","type":"app","v":1}"#;

    #[test]
    fn the_link_is_taken_from_the_json_line() {
        let url = parse(&format!("noise\n{LINK}\n"), true).unwrap();
        assert_eq!(url.port(), Some(5123));
    }

    #[test]
    fn a_link_from_a_failed_run_or_to_elsewhere_is_not_taken() {
        assert_eq!(parse(LINK, false), Err(Failure::Refused(String::new())));
        let foreign = r#"{"type":"app","link":"http://example.com:1/#pair=0f"}"#;
        assert_eq!(parse(foreign, true), Err(Failure::Refused(String::new())));
    }

    #[test]
    fn what_the_program_said_is_kept_and_cleaned() {
        let said = "{\"type\":\"error\",\"message\":\"built without\\u001b[2K the app\"}";
        assert_eq!(parse(said, false), Err(Failure::Refused("built without[2K the app".into())));
    }

    #[cfg(unix)]
    #[test]
    fn a_program_that_hangs_is_ended() {
        let child = Command::new("/bin/sleep").arg("30").stdout(Stdio::piped()).spawn().unwrap();
        let start = Instant::now();
        assert_eq!(finish(child, Duration::from_millis(100)), Err(Failure::NoAnswer));
        assert!(start.elapsed() < Duration::from_secs(10));
    }

    #[cfg(unix)]
    #[test]
    fn a_program_left_running_does_not_hold_the_answer() {
        let mut command = Command::new("/bin/sh");
        command.args(["-c", "/bin/sleep 20 & echo here"]).stdout(Stdio::piped());
        let start = Instant::now();
        assert_eq!(finish(command.spawn().unwrap(), Duration::from_secs(5)), Ok(("here\n".into(), true)));
        assert!(start.elapsed() < Duration::from_secs(10));
    }

    #[cfg(unix)]
    #[test]
    fn a_program_that_cannot_run_gives_no_answer() {
        assert_eq!(ask(Path::new("/nonexistent/pahreba"), "en", None, None), Err(Failure::NoAnswer));
    }
}
