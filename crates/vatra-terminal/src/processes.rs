//! Ending everything the terminal started: the program, its jobs and their children.
//!
//! The program leads its own session (the PTY made it so). A shell puts every job into a process
//! group of its own, so killing one group is not enough: members of the session and descendants are
//! looked up and signalled one by one as well. A program that starts a session of its own *and*
//! loses its parent has left the terminal and is not found.
#![allow(unsafe_code)]

use std::collections::HashSet;

/// What has been found to belong to the terminal. It only grows: a process that loses its parent
/// stays known.
pub(crate) struct Family {
    leader: u32,
    #[cfg_attr(windows, allow(dead_code))]
    known: HashSet<u32>,
}

impl Family {
    pub(crate) fn new(leader: u32) -> Self {
        Self { leader, known: HashSet::new() }
    }
}

#[cfg(unix)]
mod unix {
    use super::Family;

    pub(crate) enum Signal {
        Hangup,
        Kill,
    }

    impl Family {
        /// Looks again and returns how many processes of the terminal are alive. The program itself
        /// counts until it has been reaped.
        pub(crate) fn alive(&mut self) -> usize {
            let Ok(leader) = i32::try_from(self.leader) else { return 0 };
            let processes = list();
            let in_session = |pid: i32| {
                // SAFETY: getsid only reads; an unknown pid is an error, not undefined behaviour.
                unsafe { libc::getsid(pid) == leader }
            };
            loop {
                let before = self.known.len();
                for &(pid, parent) in &processes {
                    let found = in_session(pid)
                        || u32::try_from(parent).is_ok_and(|p| p == self.leader || self.known.contains(&p));
                    if found && pid > 1 && u32::try_from(pid).is_ok_and(|p| p != std::process::id()) {
                        self.known.insert(pid.unsigned_abs());
                    }
                }
                if self.known.len() == before {
                    break;
                }
            }
            self.known.retain(|&pid| processes.iter().any(|&(p, _)| p.unsigned_abs() == pid));
            self.known.len()
        }

        pub(crate) fn signal(&self, signal: &Signal) {
            let Ok(leader) = i32::try_from(self.leader) else { return };
            // Never the caller's own group, init or "everyone".
            if leader <= 1 {
                return;
            }
            let number = match signal {
                Signal::Hangup => libc::SIGHUP,
                Signal::Kill => libc::SIGKILL,
            };
            let targets = self.known.iter().filter_map(|&pid| i32::try_from(pid).ok()).filter(|&pid| pid > 1);
            // SAFETY: plain signals to a group and to processes that were just seen to belong to
            // this terminal. A vanished target is an error that is ignored.
            unsafe {
                libc::killpg(leader, number);
                for pid in targets {
                    libc::kill(pid, number);
                    if number == libc::SIGHUP {
                        // A stopped job would not see the hangup.
                        libc::kill(pid, libc::SIGCONT);
                    }
                }
            }
        }
    }

    /// Living processes as `(pid, parent)`.
    #[cfg(target_os = "linux")]
    fn list() -> Vec<(i32, i32)> {
        let Ok(entries) = std::fs::read_dir("/proc") else { return Vec::new() };
        entries
            .filter_map(|entry| {
                let pid: i32 = entry.ok()?.file_name().to_str()?.parse().ok()?;
                let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
                // The name may contain spaces and brackets, the fields start after the last one.
                let mut fields = stat.rsplit_once(')')?.1.split_whitespace();
                let state = fields.next()?;
                let parent = fields.next()?.parse().ok()?;
                (state != "Z").then_some((pid, parent))
            })
            .collect()
    }

    #[cfg(target_os = "macos")]
    fn list() -> Vec<(i32, i32)> {
        let mut pids = vec![0i32; 16 * 1024];
        let bytes = i32::try_from(size_of_val(pids.as_slice())).unwrap_or(i32::MAX);
        // SAFETY: the buffer is writable and its size in bytes is what is passed.
        let count = unsafe { libc::proc_listallpids(pids.as_mut_ptr().cast(), bytes) };
        pids.truncate(usize::try_from(count).unwrap_or(0));
        pids.into_iter().filter(|&pid| pid > 0).filter_map(|pid| Some((pid, parent_of(pid)?))).collect()
    }

    /// `None` for a process that has ended, zombies included.
    #[cfg(target_os = "macos")]
    fn parent_of(pid: i32) -> Option<i32> {
        const ZOMBIE: u32 = 5;
        // SAFETY: a plain C struct of integers, for which all zeroes is a value.
        let mut info: libc::proc_bsdinfo = unsafe { std::mem::zeroed() };
        let size = i32::try_from(size_of::<libc::proc_bsdinfo>()).ok()?;
        // SAFETY: `info` is writable and exactly `size` bytes long.
        let written =
            unsafe { libc::proc_pidinfo(pid, libc::PROC_PIDTBSDINFO, 0, std::ptr::from_mut(&mut info).cast(), size) };
        (written == size && info.pbi_status != ZOMBIE).then_some(i32::try_from(info.pbi_ppid).ok()?)
    }

    /// Other systems: only the process group is reached.
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    fn list() -> Vec<(i32, i32)> {
        Vec::new()
    }
}

#[cfg(unix)]
pub(crate) use unix::Signal;

#[cfg(windows)]
impl Family {
    /// Ends the program and its children with the tool of the system.
    pub(crate) fn kill_tree(&self) {
        let _ = std::process::Command::new("taskkill").args(["/T", "/F", "/PID", &self.leader.to_string()]).output();
    }
}
