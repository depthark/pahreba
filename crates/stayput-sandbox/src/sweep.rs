//! macOS has no PID namespaces and a daemon leaves its process group, so the processes of a run
//! are found by their sandbox: each profile allows one name that no other sandbox allows.
//! `sandbox_check` is private to Apple; the probe fails if it stops working.
#![allow(unsafe_code)]

use std::{
    ffi::{CString, c_char, c_int},
    thread,
    time::{Duration, Instant},
};

unsafe extern "C" {
    fn sandbox_check(pid: libc::pid_t, operation: *const c_char, filter: c_int, ...) -> c_int;
}

const BY_GLOBAL_NAME: c_int = 2;
const WITHOUT_REPORT: c_int = 0x4000_0000;

fn allows(pid: libc::pid_t, name: &CString) -> Option<bool> {
    // SAFETY: both strings are NUL-terminated and outlive the call; the one variadic argument is
    // the name that the filter type asks for.
    let answer = unsafe { sandbox_check(pid, c"mach-lookup".as_ptr(), BY_GLOBAL_NAME | WITHOUT_REPORT, name.as_ptr()) };
    match answer {
        0 => Some(true),
        1 => Some(false),
        _ => None,
    }
}

/// Processes whose sandbox allows `marker` but not a name that nobody was given. An unsandboxed
/// process allows both, so it is never counted.
pub(crate) fn marked(marker: &str) -> Vec<libc::pid_t> {
    let (Ok(marker), Ok(never)) = (CString::new(marker), CString::new("stayput.never")) else { return Vec::new() };
    let mut pids: Vec<libc::pid_t> = vec![0; 16 * 1024];
    let bytes = c_int::try_from(size_of_val(pids.as_slice())).unwrap_or(0);
    // SAFETY: the buffer is writable and `bytes` is its size.
    let count = unsafe { libc::proc_listallpids(pids.as_mut_ptr().cast(), bytes) };
    pids.truncate(usize::try_from(count).unwrap_or(0));
    // SAFETY: `getpid` cannot fail.
    let own = unsafe { libc::getpid() };
    pids.retain(|&pid| {
        pid > 1 && pid != own && allows(pid, &marker) == Some(true) && allows(pid, &never) == Some(false)
    });
    pids
}

/// Stops everything first, so that nothing forks while the rest is being killed.
pub(crate) fn kill(marker: &str) {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let found = marked(marker);
        if found.is_empty() || Instant::now() >= deadline {
            return;
        }
        for signal in [libc::SIGSTOP, libc::SIGKILL] {
            for pid in marked(marker) {
                // SAFETY: a signal to a process that was just shown to belong to this run.
                unsafe { libc::kill(pid, signal) };
            }
        }
        thread::sleep(Duration::from_millis(2));
    }
}
