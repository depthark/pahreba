//! A process in the background that keeps nothing of ours open.
#![allow(unsafe_code, reason = "the standard library cannot say which handles a child inherits")]

use std::{os::windows::process::CommandExt, process::Command};

use windows_sys::Win32::{
    Foundation::{HANDLE_FLAG_INHERIT, SetHandleInformation},
    System::Console::{GetStdHandle, STD_ERROR_HANDLE, STD_INPUT_HANDLE, STD_OUTPUT_HANDLE},
};

/// No console, and no Ctrl+C from ours: `DETACHED_PROCESS` and `CREATE_NEW_PROCESS_GROUP`.
const BACKGROUND: u32 = 0x0000_0008 | 0x0000_0200;

pub fn detach(command: &mut Command) {
    // A child inherits every handle that is marked so, whatever its own output is. Ours were marked by
    // whoever started us. With them open, a program that reads our output would wait for the session to
    // end. Children that share our output are not affected: they get marked copies.
    for name in [STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, STD_ERROR_HANDLE] {
        // SAFETY: plain calls without pointers to our memory. A missing handle only makes them fail.
        unsafe { SetHandleInformation(GetStdHandle(name), HANDLE_FLAG_INHERIT, 0) };
    }
    command.creation_flags(BACKGROUND);
}
