//! The few calls the standard library does not offer: who is on the other end of a socket, and a
//! process that no terminal can end.
#![allow(unsafe_code, reason = "peer credentials, setsid and a signal handler need libc")]

use std::{
    io,
    os::{
        fd::AsRawFd,
        unix::{net::UnixStream, process::CommandExt},
    },
    process::Command,
};

pub fn euid() -> u32 {
    // SAFETY: no arguments, cannot fail.
    unsafe { libc::geteuid() }
}

/// Only the same user may talk to a session.
pub fn same_user(peer: io::Result<u32>, own: u32) -> bool {
    matches!(peer, Ok(uid) if uid == own)
}

#[cfg(any(target_os = "linux", target_os = "android"))]
pub fn peer_uid(stream: &UnixStream) -> io::Result<u32> {
    let mut cred = libc::ucred { pid: 0, uid: u32::MAX, gid: u32::MAX };
    let mut len = size_of::<libc::ucred>() as libc::socklen_t;
    // SAFETY: `cred` and `len` are valid for writes and `len` is the size of `cred`.
    let done = unsafe {
        libc::getsockopt(stream.as_raw_fd(), libc::SOL_SOCKET, libc::SO_PEERCRED, (&raw mut cred).cast(), &mut len)
    };
    if done == 0 { Ok(cred.uid) } else { Err(io::Error::last_os_error()) }
}

#[cfg(not(any(target_os = "linux", target_os = "android")))]
pub fn peer_uid(stream: &UnixStream) -> io::Result<u32> {
    let (mut uid, mut gid) = (u32::MAX, u32::MAX);
    // SAFETY: both pointers are valid for writes and the descriptor is open.
    let done = unsafe { libc::getpeereid(stream.as_raw_fd(), &mut uid, &mut gid) };
    if done == 0 { Ok(uid) } else { Err(io::Error::last_os_error()) }
}

/// The child gets its own session, so closing the terminal does not reach it, and inherits no
/// descriptor but the three the caller set.
pub fn detach(command: &mut Command) {
    // SAFETY: no arguments besides the name of the limit.
    let limit = unsafe { libc::sysconf(libc::_SC_OPEN_MAX) };
    let end = i32::try_from(limit).unwrap_or(i32::MAX).clamp(256, 65_536);
    // SAFETY: the closure runs between fork and exec and calls only async-signal-safe functions
    // (setsid, fcntl). It allocates nothing.
    unsafe {
        command.pre_exec(move || {
            if libc::setsid() == -1 {
                return Err(io::Error::last_os_error());
            }
            // Marked, not closed: the standard library still needs its own pipe until exec.
            for fd in 3..end {
                libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC);
            }
            Ok(())
        });
    }
}

extern "C" fn nothing(_: libc::c_int) {}

/// SIGHUP does not end the session. A handler, not "ignore", so that programs the session starts
/// get the default back.
pub fn survive_hangup() {
    // SAFETY: `nothing` does nothing, so it is safe to run at any moment.
    unsafe {
        libc::signal(libc::SIGHUP, nothing as *const () as libc::sighandler_t);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_same_user_is_let_in() {
        assert!(same_user(Ok(501), 501));
        assert!(!same_user(Ok(0), 501), "not even root");
        assert!(!same_user(Ok(502), 501));
        assert!(!same_user(Err(io::Error::other("unknown")), 501), "unknown is no");
    }

    #[test]
    fn the_peer_of_our_own_socket_is_us() {
        let (a, _b) = UnixStream::pair().unwrap();
        assert_eq!(peer_uid(&a).unwrap(), euid());
    }
}
