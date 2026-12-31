//! The environment of the program: chosen, never inherited whole.

use portable_pty::CommandBuilder;

use crate::{TerminalOptions, resume::TOKEN_VARIABLE};

/// What a shell needs from the process that starts it. Everything else, keys and tokens of the
/// host included, stays behind; the caller passes more through `TerminalOptions::env`.
const INHERITED: &[&str] = &[
    "HOME",
    "USER",
    "LOGNAME",
    "SHELL",
    "PATH",
    "LANG",
    "LANGUAGE",
    "TZ",
    "TMPDIR",
    "DISPLAY",
    "WAYLAND_DISPLAY",
    "XDG_RUNTIME_DIR",
    "XDG_CONFIG_HOME",
    "XDG_DATA_HOME",
    "XDG_CACHE_HOME",
    "XDG_SESSION_TYPE",
    "DBUS_SESSION_BUS_ADDRESS",
    "SSH_AUTH_SOCK",
    "TERMINFO",
    // Windows
    "SystemRoot",
    "SystemDrive",
    "windir",
    "ComSpec",
    "PATHEXT",
    "TEMP",
    "TMP",
    "USERPROFILE",
    "USERNAME",
    "HOMEDRIVE",
    "HOMEPATH",
    "APPDATA",
    "LOCALAPPDATA",
    "ProgramData",
    "ProgramFiles",
];

/// The program that is started when none is named.
pub(crate) fn default_program() -> String {
    if cfg!(windows) {
        "powershell.exe".into()
    } else {
        std::env::var("SHELL").ok().filter(|s| !s.is_empty()).unwrap_or_else(|| "/bin/sh".into())
    }
}

fn is_inherited(name: &str) -> bool {
    name.starts_with("LC_")
        || INHERITED
            .iter()
            .any(|wanted| if cfg!(windows) { wanted.eq_ignore_ascii_case(name) } else { *wanted == name })
}

pub(crate) fn command(options: &TerminalOptions, folder: &str, session: &str, token: Option<&str>) -> CommandBuilder {
    let program = options.program.clone().unwrap_or_else(default_program);
    let mut command = CommandBuilder::new(program);
    command.args(&options.args);
    command.env_clear();
    for (name, value) in std::env::vars_os() {
        if name.to_str().is_some_and(is_inherited) {
            command.env(name, value);
        }
    }
    command.env("TERM", "xterm-256color");
    command.env("COLORTERM", "truecolor");
    for (name, value) in &options.env {
        command.env(name, value);
    }
    if !session.is_empty() {
        command.env("PAHREBA_SESSION", session);
    }
    if let Some(token) = token {
        command.env(TOKEN_VARIABLE, token);
    } else {
        command.env_remove(TOKEN_VARIABLE);
    }
    let folder = options.cwd.clone().or_else(|| (!folder.is_empty()).then(|| folder.into()));
    if let Some(folder) = folder {
        command.cwd(folder);
    }
    command
}
