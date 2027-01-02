//! `stayput terminal` with a real shell in a real pseudo terminal.
#![cfg(unix)]
#![allow(unsafe_code, reason = "the size of a pseudo terminal needs libc")]
#![allow(clippy::unwrap_used, clippy::panic, reason = "a failed step must fail the test")]

mod common;

use std::{os::fd::AsRawFd, process::Command, thread, time::Duration};

use common::{Terminal, pseudo_terminal, stayput};

struct Setup {
    folder: tempfile::TempDir,
    home: tempfile::TempDir,
}

impl Setup {
    fn new() -> Self {
        Self { folder: tempfile::tempdir().unwrap(), home: tempfile::tempdir().unwrap() }
    }

    fn stayput(&self, args: &[&str]) -> Command {
        let mut command = stayput(self.folder.path(), self.home.path());
        command.env("PATH", "/usr/bin:/bin").env("SHELL", "/bin/sh").env("PS1", "ready> ").args(args);
        command
    }

    fn terminal(&self, args: &[&str], cols: u16, rows: u16) -> Terminal {
        let pair = pseudo_terminal();
        resize(pair.0.as_raw_fd(), cols, rows);
        Terminal::of(self.stayput(args), pair, None, None)
    }
}

impl Drop for Setup {
    fn drop(&mut self) {
        let _ = self.stayput(&["stop"]).output();
    }
}

fn resize(fd: i32, cols: u16, rows: u16) {
    let size = libc::winsize { ws_row: rows, ws_col: cols, ws_xpixel: 0, ws_ypixel: 0 };
    // SAFETY: an open terminal and a valid structure.
    assert_eq!(unsafe { libc::ioctl(fd, libc::TIOCSWINSZ, &size) }, 0);
}

/// Waits for the end. The output of a terminal session has escape sequences, so it is not checked.
fn over(mut terminal: Terminal) -> Option<i32> {
    for _ in 0..1000 {
        if !terminal.running() {
            return terminal.child.wait().unwrap().code();
        }
        thread::sleep(Duration::from_millis(10));
    }
    panic!("still running: {:?}", terminal.text());
}

#[test]
fn a_shell_goes_on_when_nobody_looks() {
    let setup = Setup::new();
    let mut first = setup.terminal(&["terminal", "--name", "t"], 90, 20);
    first.wait_for("To leave: Ctrl-B, then D", 1);
    // The sum shows that the shell ran it: what was typed is echoed too.
    first.keys("echo sum-$((40+2)); stty size\n");
    first.wait_for("sum-42", 1);
    first.wait_for("20 90", 1);
    resize(first.master.as_raw_fd(), 70, 15);
    thread::sleep(Duration::from_millis(500));
    first.keys("stty size\n");
    first.wait_for("15 70", 1);
    first.keys("KEPT=here; (sleep 1; echo later-$((1+1)) > made) &\n");
    first.keys("\u{2}d");
    first.wait_for("t goes on in the background", 1);
    assert_eq!(over(first), Some(0));

    let listed = String::from_utf8(setup.stayput(&["sessions"]).output().unwrap().stdout).unwrap();
    assert!(listed.contains("t: ") && listed.contains("terminal"), "{listed}");
    // Work goes on although no terminal is open.
    let made = setup.folder.path().join("made");
    for _ in 0..500 {
        if made.exists() {
            break;
        }
        thread::sleep(Duration::from_millis(10));
    }
    assert!(made.exists());

    // A second person sees the old screen, the same shell, and its end.
    let mut second = setup.terminal(&["attach", "t"], 70, 15);
    second.wait_for("sum-42", 1);
    second.keys("echo still-$KEPT\n");
    second.wait_for("still-here", 1);
    second.keys("exit\n");
    second.wait_for("The session is over.", 1);
    assert_eq!(over(second), Some(0));
}

#[test]
fn a_closed_window_leaves_the_shell_alone() {
    let setup = Setup::new();
    let mut first = setup.terminal(&["terminal", "--name", "t"], 80, 24);
    first.keys("echo one-$((2+3))\n");
    first.wait_for("one-5", 1);
    // As when the window is closed.
    drop(first);
    let second = setup.terminal(&["attach", "t"], 80, 24);
    second.wait_for("one-5", 1);
    // Ctrl-B twice sends one to the shell; `end` stops the shell and tells who looks.
    assert!(setup.stayput(&["end", "t"]).output().unwrap().status.success());
    second.wait_for("The session is over.", 1);
}

/// The way out is printed after the screen was cleared, or nobody could read it.
#[test]
fn the_way_out_stays_on_the_screen() {
    let setup = Setup::new();
    let how = "To leave: Ctrl-B, then D";
    let after_the_clearing = |terminal: &Terminal| {
        terminal.wait_for(how, 1);
        let text = terminal.text();
        assert!(text.rfind(how).unwrap() > text.rfind("\x1b[2J").unwrap(), "{text:?}");
    };
    let mut first = setup.terminal(&["terminal", "--name", "t"], 80, 24);
    first.wait_for("\x1b[2J", 1);
    after_the_clearing(&first);
    first.keys("echo one-$((2+3))\n");
    first.wait_for("one-5", 1);
    first.keys("\u{2}d");
    assert_eq!(over(first), Some(0));
    let second = setup.terminal(&["attach", "t"], 80, 24);
    second.wait_for("one-5", 1);
    after_the_clearing(&second);
}

/// A shell that nobody can see is not started.
#[test]
fn without_a_terminal_no_shell_is_left_behind() {
    let setup = Setup::new();
    let out = setup.stayput(&["terminal"]).stdin(std::process::Stdio::null()).output().unwrap();
    assert_eq!(out.status.code(), Some(1));
    let listed = setup.stayput(&["sessions"]).output().unwrap();
    assert!(listed.stdout.is_empty(), "{}", String::from_utf8_lossy(&listed.stdout));
}
