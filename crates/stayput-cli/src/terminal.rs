//! The only code that talks to the operating system's terminal and signals.
#![allow(unsafe_code, reason = "terminal control has no safe interface in std")]

use std::{
    io::{self, IsTerminal, Write},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{self, RecvTimeoutError},
    },
    thread,
    time::{Duration, Instant},
};

use crate::approval::Keyboard;

/// Set by Ctrl-C and `stayput stop`.
static INTERRUPTED: AtomicBool = AtomicBool::new(false);

/// A person can be asked only when both what they type and what they are told is a terminal.
pub fn can_ask() -> bool {
    std::io::stdin().is_terminal() && std::io::stderr().is_terminal()
}

/// A person types at a terminal, but what would ask them goes somewhere else.
pub fn errors_redirected() -> bool {
    std::io::stdin().is_terminal() && !std::io::stderr().is_terminal()
}

/// Standard output goes into a file, as after `> file`. A pipe is not a file.
pub fn stdout_is_file() -> bool {
    #[cfg(unix)]
    let handle = std::os::fd::AsFd::as_fd(&std::io::stdout()).try_clone_to_owned();
    #[cfg(windows)]
    let handle = std::os::windows::io::AsHandle::as_handle(&std::io::stdout()).try_clone_to_owned();
    handle.map(std::fs::File::from).and_then(|file| file.metadata()).is_ok_and(|data| data.is_file())
}

/// Standard output is a terminal.
pub fn shows_output() -> bool {
    std::io::stdout().is_terminal()
}

/// Columns of the terminal that shows the output, 80 when it cannot be asked.
pub fn width() -> usize {
    sys::width().filter(|width| *width > 0).unwrap_or(80)
}

pub fn interrupted() -> bool {
    INTERRUPTED.load(Ordering::SeqCst)
}

/// After Ctrl-C a write still gets this long, so that a slow reader sees the end.
const PATIENCE: Duration = Duration::from_millis(500);

/// A stream whose writes a Ctrl-C or `stayput stop` can give up on. Nobody may read a full pipe, and
/// a write into it never returns: the task could then neither stop nor write down that it did.
///
/// A thread writes; `flush` waits for it, so that the order of the two outputs stays and a question
/// is on the screen before the answer is read. Only an interrupted task gives up on it.
struct Escapable {
    chunks: mpsc::Sender<Vec<u8>>,
    written: mpsc::Receiver<io::Result<()>>,
    buffer: Vec<u8>,
    /// A chunk is on its way and nothing has come back.
    pending: bool,
    gave_up: bool,
    interrupted: fn() -> bool,
}

impl Escapable {
    fn new(mut stream: Box<dyn Write + Send>, interrupted: fn() -> bool) -> Self {
        let (chunks, incoming) = mpsc::channel::<Vec<u8>>();
        let (done, written) = mpsc::channel();
        thread::spawn(move || {
            for chunk in incoming {
                let result = stream.write_all(&chunk).and_then(|()| stream.flush());
                if done.send(result).is_err() {
                    break;
                }
            }
        });
        Self { chunks, written, buffer: Vec::new(), pending: false, gave_up: false, interrupted }
    }

    /// Waits for the chunk on its way.
    fn wait(&mut self) -> io::Result<()> {
        let start = Instant::now();
        while self.pending {
            // Once given up, an interrupted task does not wait again for every line.
            let patience = if self.gave_up { Duration::ZERO } else { PATIENCE };
            match self.written.recv_timeout(Duration::from_millis(20).min(patience)) {
                Ok(result) => {
                    (self.pending, self.gave_up) = (false, false);
                    return result;
                }
                Err(RecvTimeoutError::Disconnected) => return Err(io::ErrorKind::BrokenPipe.into()),
                Err(RecvTimeoutError::Timeout) if (self.interrupted)() && start.elapsed() >= patience => {
                    self.gave_up = true;
                    return Err(io::ErrorKind::TimedOut.into());
                }
                Err(RecvTimeoutError::Timeout) => {}
            }
        }
        Ok(())
    }
}

impl Write for Escapable {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.buffer.extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        if self.buffer.is_empty() {
            return Ok(());
        }
        let chunk = std::mem::take(&mut self.buffer);
        // What cannot follow a stuck chunk is dropped, so that memory does not grow.
        self.wait()?;
        self.chunks.send(chunk).map_err(|_| io::Error::from(io::ErrorKind::BrokenPipe))?;
        self.pending = true;
        self.wait()
    }
}

pub fn escapable(stream: Box<dyn Write + Send>) -> Box<dyn Write + Send> {
    Box::new(Escapable::new(stream, interrupted))
}

/// Before a new task, so that an old Ctrl-C does not stop it.
pub fn reset_interrupt() {
    INTERRUPTED.store(false, Ordering::SeqCst);
}

/// The terminal on standard input, in its normal line mode.
pub struct Tty;

impl Keyboard for Tty {
    fn discard(&mut self) {
        sys::discard_input();
    }

    fn read_line(&mut self) -> Option<String> {
        sys::read_line(&|| false)
    }
}

/// The same, until `gone` says that nobody needs the line any more.
pub struct TtyUntil<F>(pub F);

impl<F: Fn() -> bool> Keyboard for TtyUntil<F> {
    fn discard(&mut self) {
        sys::discard_input();
    }

    fn read_line(&mut self) -> Option<String> {
        sys::read_line(&self.0)
    }

    fn withdrawn(&self) -> bool {
        (self.0)()
    }
}

pub use sys::{RawMode, read_keys, read_secret, size, watch_interrupts};

#[cfg(unix)]
mod sys {
    use std::{mem::MaybeUninit, sync::atomic::Ordering};

    use super::{INTERRUPTED, interrupted};

    extern "C" fn on_signal(_: libc::c_int) {
        // A second time means that the first was not enough: leave at once.
        if INTERRUPTED.swap(true, Ordering::SeqCst) {
            // SAFETY: `_exit` may be called from a signal handler.
            unsafe { libc::_exit(130) }
        }
    }

    pub fn watch_interrupts() {
        let handler: extern "C" fn(libc::c_int) = on_signal;
        // SAFETY: a zeroed `sigaction` is valid; the handler only touches an atomic and `_exit`.
        unsafe {
            let mut action: libc::sigaction = std::mem::zeroed();
            action.sa_sigaction = handler as usize;
            libc::sigemptyset(&mut action.sa_mask);
            libc::sigaction(libc::SIGINT, &action, std::ptr::null_mut());
            libc::sigaction(libc::SIGTERM, &action, std::ptr::null_mut());
        }
    }

    /// Standard output, or standard error when output goes through a pipe.
    pub fn width() -> Option<usize> {
        [libc::STDOUT_FILENO, libc::STDERR_FILENO].into_iter().find_map(|fd| {
            // SAFETY: a zeroed `winsize` is valid and the call only fills it.
            let size = unsafe {
                let mut size: libc::winsize = std::mem::zeroed();
                (libc::ioctl(fd, libc::TIOCGWINSZ, &mut size) == 0).then_some(size)
            };
            size.map(|size| usize::from(size.ws_col))
        })
    }

    pub fn discard_input() {
        // SAFETY: flushes the input queue of descriptor 0; no memory is involved.
        unsafe { libc::tcflush(libc::STDIN_FILENO, libc::TCIFLUSH) };
    }

    /// Waits without a time limit, looking for Ctrl-C and `gone` ten times a second.
    fn wait_for_input(gone: &dyn Fn() -> bool) -> bool {
        loop {
            if interrupted() || gone() {
                return false;
            }
            // SAFETY: the set and the timeout are local and initialised; descriptor 0 fits the set.
            let ready = unsafe {
                let mut set = MaybeUninit::<libc::fd_set>::zeroed().assume_init();
                libc::FD_ZERO(&mut set);
                libc::FD_SET(libc::STDIN_FILENO, &mut set);
                let mut timeout = libc::timeval { tv_sec: 0, tv_usec: 100_000 };
                libc::select(1, &mut set, std::ptr::null_mut(), std::ptr::null_mut(), &mut timeout)
            };
            if ready > 0 {
                return true;
            }
            if ready < 0 && std::io::Error::last_os_error().kind() != std::io::ErrorKind::Interrupted {
                return false;
            }
        }
    }

    pub fn read_line(gone: &dyn Fn() -> bool) -> Option<String> {
        if !wait_for_input(gone) {
            return None;
        }
        let mut bytes = [0_u8; 4096];
        // SAFETY: the buffer is valid for its whole length.
        let count = unsafe { libc::read(libc::STDIN_FILENO, bytes.as_mut_ptr().cast(), bytes.len()) };
        let line = bytes.get(..usize::try_from(count).ok()?)?;
        // Without the newline the line was ended by end of input, which never approves.
        let line = line.strip_suffix(b"\n")?;
        Some(String::from_utf8_lossy(line).into_owned())
    }

    /// Columns and rows of the terminal on standard output.
    pub fn size() -> Option<(u16, u16)> {
        // SAFETY: a zeroed `winsize` is valid and the call only fills it.
        let size = unsafe {
            let mut size: libc::winsize = std::mem::zeroed();
            (libc::ioctl(libc::STDOUT_FILENO, libc::TIOCGWINSZ, &mut size) == 0).then_some(size)
        }?;
        (size.ws_col > 0 && size.ws_row > 0).then_some((size.ws_col, size.ws_row))
    }

    /// While it lives, every key arrives as it is typed and is not shown.
    pub struct RawMode(libc::termios);

    impl RawMode {
        pub fn start() -> Option<Self> {
            let mut old = MaybeUninit::<libc::termios>::uninit();
            // SAFETY: `tcgetattr` fills the whole structure when it returns 0.
            let old = unsafe {
                if libc::tcgetattr(libc::STDIN_FILENO, old.as_mut_ptr()) != 0 {
                    return None;
                }
                old.assume_init()
            };
            let mut raw = old;
            // SAFETY: a valid structure, changed and then set.
            let set = unsafe {
                libc::cfmakeraw(&mut raw);
                libc::tcsetattr(libc::STDIN_FILENO, libc::TCSANOW, &raw)
            };
            (set == 0).then_some(Self(old))
        }
    }

    impl Drop for RawMode {
        fn drop(&mut self) {
            // SAFETY: the settings read at the start.
            unsafe { libc::tcsetattr(libc::STDIN_FILENO, libc::TCSAFLUSH, &self.0) };
        }
    }

    /// What was typed within `wait`; 0 when nothing was. `None` at the end of input.
    pub fn read_keys(into: &mut [u8], wait: std::time::Duration) -> Option<usize> {
        let mut poll = libc::pollfd { fd: libc::STDIN_FILENO, events: libc::POLLIN, revents: 0 };
        // SAFETY: one valid structure.
        let ready = unsafe { libc::poll(&mut poll, 1, i32::try_from(wait.as_millis()).unwrap_or(i32::MAX)) };
        if ready <= 0 {
            return Some(0);
        }
        // SAFETY: the buffer is valid for its whole length.
        let count = unsafe { libc::read(libc::STDIN_FILENO, into.as_mut_ptr().cast(), into.len()) };
        usize::try_from(count).ok().filter(|count| *count > 0)
    }

    /// Reads a line without showing it. `prompt` is called when typing is already hidden.
    pub fn read_secret(prompt: impl FnOnce()) -> Option<String> {
        let mut old = MaybeUninit::<libc::termios>::uninit();
        // SAFETY: `tcgetattr` fills the whole structure when it returns 0.
        let old = unsafe {
            if libc::tcgetattr(libc::STDIN_FILENO, old.as_mut_ptr()) != 0 {
                return None;
            }
            old.assume_init()
        };
        let mut hidden = old;
        hidden.c_lflag &= !libc::ECHO;
        // SAFETY: a valid structure; the call also throws away type-ahead.
        if unsafe { libc::tcsetattr(libc::STDIN_FILENO, libc::TCSAFLUSH, &hidden) } != 0 {
            return None;
        }
        prompt();
        let secret = read_line(&|| false);
        // SAFETY: the settings read above.
        unsafe { libc::tcsetattr(libc::STDIN_FILENO, libc::TCSAFLUSH, &old) };
        secret
    }
}

#[cfg(windows)]
mod sys {
    use std::sync::atomic::Ordering;

    use windows_sys::{
        Win32::System::Console::{
            CONSOLE_SCREEN_BUFFER_INFO, ENABLE_ECHO_INPUT, FlushConsoleInputBuffer, GetConsoleMode,
            GetConsoleScreenBufferInfo, GetStdHandle, ReadConsoleW, STD_ERROR_HANDLE, STD_INPUT_HANDLE,
            STD_OUTPUT_HANDLE, SetConsoleCtrlHandler, SetConsoleMode,
        },
        core::BOOL,
    };

    use super::{INTERRUPTED, interrupted};

    /// Not written yet: a terminal session is shown on Unix only.
    pub struct RawMode;

    impl RawMode {
        pub fn start() -> Option<Self> {
            None
        }
    }

    impl Drop for RawMode {
        fn drop(&mut self) {}
    }

    pub fn size() -> Option<(u16, u16)> {
        None
    }

    pub fn read_keys(_: &mut [u8], _: std::time::Duration) -> Option<usize> {
        None
    }

    unsafe extern "system" fn on_control(_: u32) -> BOOL {
        // Not handled the second time, so that the system ends the process.
        BOOL::from(!INTERRUPTED.swap(true, Ordering::SeqCst))
    }

    pub fn watch_interrupts() {
        // SAFETY: the handler only touches an atomic.
        unsafe { SetConsoleCtrlHandler(Some(on_control), 1) };
    }

    /// The visible window of standard output, or of standard error when output goes through a pipe.
    pub fn width() -> Option<usize> {
        [STD_OUTPUT_HANDLE, STD_ERROR_HANDLE].into_iter().find_map(|which| {
            // SAFETY: a zeroed structure is valid and the call only fills it.
            let info = unsafe {
                let mut info: CONSOLE_SCREEN_BUFFER_INFO = std::mem::zeroed();
                (GetConsoleScreenBufferInfo(GetStdHandle(which), &mut info) != 0).then_some(info)
            };
            info.and_then(|info| usize::try_from(info.srWindow.Right - info.srWindow.Left + 1).ok())
        })
    }

    pub fn discard_input() {
        // SAFETY: a standard handle of this process.
        unsafe { FlushConsoleInputBuffer(GetStdHandle(STD_INPUT_HANDLE)) };
    }

    /// Waits in the system: `gone` is only looked at before.
    pub fn read_line(gone: &dyn Fn() -> bool) -> Option<String> {
        if gone() {
            return None;
        }
        let mut units = [0_u16; 4096];
        let mut count = 0;
        // SAFETY: the buffer holds as many units as the length says.
        let ok = unsafe {
            let handle = GetStdHandle(STD_INPUT_HANDLE);
            ReadConsoleW(handle, units.as_mut_ptr().cast(), units.len() as u32, &mut count, std::ptr::null())
        };
        let line = String::from_utf16_lossy(units.get(..count as usize)?);
        // Ctrl-C gives nothing; Ctrl-Z is end of input. Neither approves.
        if ok == 0 || interrupted() || line.starts_with('\u{1a}') {
            return None;
        }
        line.strip_suffix("\r\n").map(str::to_owned)
    }

    /// Reads a line without showing it. `prompt` is called when typing is already hidden.
    pub fn read_secret(prompt: impl FnOnce()) -> Option<String> {
        let mut old = 0;
        // SAFETY: a standard handle and a local variable for its mode.
        let handle = unsafe { GetStdHandle(STD_INPUT_HANDLE) };
        // SAFETY: as above.
        if unsafe { GetConsoleMode(handle, &mut old) } == 0 {
            return None;
        }
        // SAFETY: the same handle with one mode bit cleared.
        if unsafe { SetConsoleMode(handle, old & !ENABLE_ECHO_INPUT) } == 0 {
            return None;
        }
        discard_input();
        prompt();
        let secret = read_line(&|| false);
        // SAFETY: restores the mode read above.
        unsafe { SetConsoleMode(handle, old) };
        secret
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex, atomic::AtomicBool};

    use super::*;

    /// A full pipe: a write returns only after the test lets it.
    struct Held {
        release: mpsc::Receiver<()>,
        written: Arc<Mutex<Vec<u8>>>,
    }

    impl Write for Held {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            let _ = self.release.recv();
            self.written.lock().map_err(|_| io::Error::other("poisoned"))?.extend_from_slice(bytes);
            Ok(bytes.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    static STOPPED: AtomicBool = AtomicBool::new(false);

    /// Giving up is for an interrupted task only. Without an interrupt a line, such as a question,
    /// is on the screen when `flush` returns, also right after lines were given up on.
    #[test]
    fn only_an_interrupted_task_gives_up_on_a_write() {
        let (release, held) = mpsc::channel();
        let written = Arc::new(Mutex::new(Vec::new()));
        let stream = Held { release: held, written: Arc::clone(&written) };
        let mut out = Escapable::new(Box::new(stream), || STOPPED.load(Ordering::SeqCst));
        STOPPED.store(true, Ordering::SeqCst);
        let mut say = |line: &str| out.write_all(line.as_bytes()).and_then(|()| out.flush());
        assert!(say("stuck ").is_err());
        assert!(say("dropped ").is_err());
        STOPPED.store(false, Ordering::SeqCst);
        let later = thread::spawn(move || {
            thread::sleep(Duration::from_millis(100));
            drop(release);
        });
        assert!(say("question").is_ok());
        assert_eq!(written.lock().map(|bytes| bytes.clone()).unwrap_or_default(), b"stuck question");
        assert!(later.join().is_ok());
    }
}
