//! A terminal session in this terminal: keys go there, its screen comes here.

use std::{
    io::Write,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    thread,
    time::Duration,
};

use base64::{Engine, engine::general_purpose::STANDARD};
use stayput_contracts::{
    Exit, SessionEvent, SessionInfo,
    session::{FromSession, ToSession},
};
use stayput_host::{Connection, Sender};
use stayput_terminal::with_line;

use crate::{
    App,
    safe::safe,
    sentences::width_of,
    terminal::{self, RawMode},
};

/// Ctrl-B, then d leaves. Ctrl-B twice sends one Ctrl-B.
const PREFIX: u8 = 0x02;
const LOOK: Duration = Duration::from_millis(200);
/// What a program may have switched on in the person's terminal: other screen, hidden cursor, colours,
/// mouse, marked paste, scroll region, line wrap, origin, insert mode, character sets, cursor shape. The
/// region moves the cursor, so it ends in the last line.
const RESET: &[u8] =
    b"\x1b[?1049l\x1b[?25h\x1b[0m\x1b[?1000l\x1b[?1002l\x1b[?1003l\x1b[?1006l\x1b[?1004l\x1b[?2004l\x1b[?1l\x1b>\
      \x1b[r\x1b[?7h\x1b[?6l\x1b[4l\x1b(B\x1b)B\x0f\x1b[0 q\x1b[999;1H\r\n";

/// Splits what was typed into keys for the program and the wish to leave.
#[derive(Default)]
struct Keys {
    prefix: bool,
}

impl Keys {
    /// The keys to pass on, and whether the person leaves. What follows the wish is dropped.
    fn take(&mut self, typed: &[u8]) -> (Vec<u8>, bool) {
        let mut out = Vec::with_capacity(typed.len());
        for &key in typed {
            if !std::mem::take(&mut self.prefix) {
                if key == PREFIX {
                    self.prefix = true
                } else {
                    out.push(key)
                }
                continue;
            }
            match key {
                b'd' | b'D' => return (out, true),
                PREFIX => out.push(PREFIX),
                other => out.extend([PREFIX, other]),
            }
        }
        (out, false)
    }
}

pub fn follow(app: &App, info: &SessionInfo, connection: Connection) -> Exit {
    let say = |text: &str| app.screen.lock().say(text);
    if !terminal::can_ask() || !terminal::shows_output() {
        app.screen.lock().failure(&app.lang.t("terminal-needs-terminal"));
        return Exit::Error;
    }
    let note = app.lang.t("terminal-how-to-leave");
    let sender = connection.sender();
    let size = terminal::size().unwrap_or((80, 24));
    let resize = |(cols, rows)| sender.send(&ToSession::Resize { cols, rows }).is_ok();
    resize(size);
    let Some(mode) = RawMode::start() else {
        app.screen.lock().failure(&app.lang.t("terminal-needs-terminal"));
        return Exit::Error;
    };
    let ended = Arc::new(AtomicU64::new(RUNNING));
    let shower = {
        let ended = Arc::clone(&ended);
        thread::spawn(move || show(connection, &ended, &note))
    };
    let left = type_into(&sender, &ended, size, resize);
    // Asked now: when the connection is dropped, the reader takes that for the end too.
    let goes_on = left && ended.load(Ordering::Acquire) == RUNNING;
    if left {
        // Drops the connection; the session goes on.
        sender.finish();
    }
    let _ = shower.join();
    let _ = std::io::stdout().write_all(RESET).and_then(|()| std::io::stdout().flush());
    drop(mode);
    if goes_on {
        say(&app.lang.about("session-goes-on", "name", &safe(&info.name, false)));
        return Exit::Done;
    }
    say(&app.lang.t("session-over"));
    if ended.load(Ordering::Acquire) == FINE { Exit::Done } else { Exit::Error }
}

const RUNNING: u64 = 0;
const FINE: u64 = 1;
const FAILED: u64 = 2;

/// Writes the screen and what follows. The session has already filtered what the program writes.
fn show(mut connection: Connection, ended: &AtomicU64, note: &str) {
    let mut out = std::io::stdout();
    let mut exit = FAILED;
    let mut told = false;
    while let Ok(Some(message)) = connection.recv() {
        let FromSession::Event { event, .. } = message else { continue };
        let (data, screen) = match *event {
            SessionEvent::Output { data } => (data, false),
            SessionEvent::Screen { data, .. } => (data, true),
            SessionEvent::Ended { exit: how } => {
                exit = if how == Exit::Done { FINE } else { FAILED };
                continue;
            }
            _ => continue,
        };
        let Ok(mut bytes) = STANDARD.decode(data) else { continue };
        // The screen is cleared first, then the way out is said, then the terminal drawn below it.
        if screen {
            let cols = terminal::size().map_or(80, |(cols, _)| usize::from(cols).max(1));
            bytes = with_line(&bytes, note, width_of(note).div_ceil(cols));
            bytes.splice(0..0, *b"\x1b[H\x1b[2J");
            told = true;
        } else if !std::mem::replace(&mut told, true) {
            bytes.splice(0..0, format!("{note}\r\n").into_bytes());
        }
        if out.write_all(&bytes).and_then(|()| out.flush()).is_err() {
            break;
        }
    }
    ended.store(exit, Ordering::Release);
}

/// Passes keys on until the person leaves (`true`) or the session ends.
fn type_into(sender: &Sender, ended: &AtomicU64, mut size: (u16, u16), resize: impl Fn((u16, u16)) -> bool) -> bool {
    let mut keys = Keys::default();
    let mut typed = [0; 4096];
    loop {
        if ended.load(Ordering::Acquire) != RUNNING {
            return false;
        }
        // The terminal was closed or the program was asked to end: the session goes on.
        if terminal::interrupted() {
            return true;
        }
        if let Some(now) = terminal::size().filter(|now| *now != size) {
            size = now;
            resize(now);
        }
        let Some(count) = terminal::read_keys(&mut typed, LOOK) else { return true };
        let (out, leave) = keys.take(typed.get(..count).unwrap_or_default());
        if !out.is_empty() && sender.send(&ToSession::Type { data: STANDARD.encode(&out) }).is_err() {
            return false;
        }
        if leave {
            return true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_pass_through_and_the_prefix_leaves() {
        let mut keys = Keys::default();
        assert_eq!(keys.take(b"ls\r\x03"), (b"ls\r\x03".to_vec(), false));
        assert_eq!(keys.take(b"a\x02\x02b"), (b"a\x02b".to_vec(), false));
        assert_eq!(keys.take(b"\x02x"), (b"\x02x".to_vec(), false));
        // The two keys may come one by one.
        assert_eq!(keys.take(b"\x02"), (Vec::new(), false));
        assert_eq!(keys.take(b"drm -rf"), (Vec::new(), true));
    }
}
