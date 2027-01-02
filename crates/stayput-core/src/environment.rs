//! What a command may see of this computer. Collected here and never influenced by the model.

use std::{
    env, fs,
    path::{Path, PathBuf},
    time::Duration,
};

use stayput_guard::{Limits, RunEnvironment};

use crate::workspace::Workspace;

/// Long enough for a build, short enough to notice a command that hangs.
const WALL: Duration = Duration::from_secs(10 * 60);
const OUTPUT_BYTES: usize = 64 * 1024;

/// Folders in the home folder where developer tools live. Listed one by one: their parents hold
/// key stores and settings of other programs.
const TOOLCHAINS: &[&str] = &[
    ".cargo",
    ".rustup",
    ".nvm/versions",
    ".volta/tools",
    ".pyenv/versions",
    ".asdf/installs",
    ".local/share/mise/installs",
    ".sdkman/candidates",
    ".bun/bin",
    ".deno/bin",
];

/// `scratch` is an empty folder that becomes HOME and TMPDIR of the commands.
#[must_use]
pub fn run_environment(workspace: &Workspace, scratch: &Path) -> RunEnvironment {
    let home = env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from);
    collect(workspace.root(), scratch, home.as_deref(), env::var_os("PATH").unwrap_or_default().as_os_str())
}

fn collect(workspace: &Path, scratch: &Path, home: Option<&Path>, path: &std::ffi::OsStr) -> RunEnvironment {
    let mut read_only: Vec<PathBuf> = Vec::new();
    let mut variables = vec![
        ("LANG", "C.UTF-8".to_owned()),
        ("TERM", "dumb".to_owned()),
        ("NO_COLOR", "1".to_owned()),
        ("PAGER", "cat".to_owned()),
        ("GIT_PAGER", "cat".to_owned()),
        ("GIT_TERMINAL_PROMPT", "0".to_owned()),
        // The settings of the whole computer may lie where the sandbox forbids reading (Homebrew),
        // which makes every git command fail. The user's own settings are out of reach as well.
        ("GIT_CONFIG_NOSYSTEM", "1".to_owned()),
        // A folder that only looks like a repository must not make git run its settings.
        ("GIT_CONFIG_COUNT", "1".to_owned()),
        ("GIT_CONFIG_KEY_0", "safe.bareRepository".to_owned()),
        ("GIT_CONFIG_VALUE_0", "explicit".to_owned()),
    ];
    if let Some(home) = home {
        read_only.extend(TOOLCHAINS.iter().map(|name| home.join(name)).filter(|path| path.is_dir()));
        for (name, folder) in [("CARGO_HOME", ".cargo"), ("RUSTUP_HOME", ".rustup")] {
            if home.join(folder).is_dir() {
                variables.push((name, home.join(folder).to_string_lossy().into_owned()));
            }
        }
    }
    // A program from the folder of the task must never be found by its bare name.
    let programs: Vec<PathBuf> = env::split_paths(path)
        .filter(|entry| entry.is_absolute() && fs::canonicalize(entry).is_ok_and(|real| !real.starts_with(workspace)))
        .collect();
    let programs = env::join_paths(programs).unwrap_or_default().to_string_lossy().into_owned();
    let scratch_text = scratch.to_string_lossy().into_owned();
    variables.extend([
        ("PATH", if programs.is_empty() { "/usr/bin:/bin".to_owned() } else { programs }),
        ("HOME", scratch_text.clone()),
        ("TMPDIR", scratch_text),
    ]);
    RunEnvironment {
        workspace: workspace.to_path_buf(),
        scratch: scratch.to_path_buf(),
        read_only,
        env: variables.into_iter().map(|(name, value)| (name.to_owned(), value)).collect(),
        limits: Limits { wall: WALL, output_bytes: OUTPUT_BYTES },
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, reason = "a failed step must fail the test")]
mod tests {
    use super::*;

    #[test]
    fn a_command_sees_tools_but_not_the_home_folder_or_programs_of_the_task() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        for folder in ["home/.cargo/bin", "home/.ssh", "work/bin", "scratch"] {
            fs::create_dir_all(root.join(folder)).unwrap();
        }
        let path = env::join_paths([root.join("home/.cargo/bin"), root.join("work/bin"), "relative".into()]).unwrap();
        let got = collect(&root.join("work"), &root.join("scratch"), Some(&root.join("home")), &path);
        assert_eq!(got.read_only, [root.join("home/.cargo")]);
        let value = |name: &str| got.env.iter().find(|(key, _)| key == name).unwrap().1.clone();
        assert_eq!(value("PATH"), root.join("home/.cargo/bin").to_string_lossy());
        assert_eq!(value("HOME"), root.join("scratch").to_string_lossy());
    }
}
