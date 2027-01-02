//! Where the `stayput` program is: next to this one (as in a bundle), then on the `PATH`.

use std::{
    ffi::{OsStr, OsString},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::Duration,
};

use crate::link::finish;

pub const NAME: &str = if cfg!(windows) { "stayput.exe" } else { "stayput" };

/// Entries of `PATH` that are not absolute are skipped: they would run whatever lies in the current
/// folder.
#[must_use]
pub fn find(own_folder: Option<&Path>, path: Option<&OsStr>) -> Option<PathBuf> {
    let listed = path.into_iter().flat_map(std::env::split_paths).filter(|folder| folder.is_absolute());
    own_folder.map(Path::to_owned).into_iter().chain(listed).map(|folder| folder.join(NAME)).find(|file| runs(file))
}

/// The `PATH` that macOS gives to a program started from the Finder or the Dock.
const BARE: &str = "/usr/bin:/bin:/usr/sbin:/sbin";
const LIMIT: Duration = Duration::from_secs(5);

/// The `PATH` for `stayput` and its sessions. From the Finder it is the bare one, without the tools of the
/// person, so their shell is asked for its own, as other editors do.
#[must_use]
pub fn person_path(own: Option<OsString>, shell: Option<&OsStr>) -> Option<OsString> {
    if own.as_deref() != Some(OsStr::new(BARE)) {
        return own;
    }
    let asked = shell.map(Path::new).filter(|shell| shell.is_absolute()).and_then(|shell| {
        let mut command = Command::new(shell);
        command.args(["-ilc", r#"printf '\n@@%s@@\n' "$PATH""#]);
        command.env("PATH", BARE).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
        let (said, _) = finish(command.spawn().ok()?, LIMIT).ok()?;
        // Start-up files may print anything around it.
        let path = said.rsplit_once("@@")?.0.rsplit_once("@@")?.1;
        (path.contains('/') && !path.contains('\n')).then(|| OsString::from(path))
    });
    asked.or(own)
}

fn runs(file: &Path) -> bool {
    let Ok(meta) = file.metadata() else { return false };
    #[cfg(unix)]
    let allowed = std::os::unix::fs::PermissionsExt::mode(&meta.permissions()) & 0o111 != 0;
    #[cfg(not(unix))]
    let allowed = true;
    meta.is_file() && allowed
}

#[cfg(test)]
#[allow(clippy::unwrap_used, reason = "a failed step must fail the test")]
mod tests {
    use std::{env::join_paths, fs};

    use super::*;

    fn program(folder: &Path, mode: u32) -> PathBuf {
        fs::create_dir_all(folder).unwrap();
        let file = folder.join(NAME);
        fs::write(&file, "").unwrap();
        #[cfg(unix)]
        fs::set_permissions(&file, std::os::unix::fs::PermissionsExt::from_mode(mode)).unwrap();
        #[cfg(not(unix))]
        let _ = mode;
        file
    }

    #[test]
    fn the_one_next_to_us_wins_then_the_path() {
        let temp = tempfile::tempdir().unwrap();
        let (own, other) = (temp.path().join("own"), temp.path().join("other"));
        let path = join_paths([&other]).unwrap();
        assert_eq!(find(Some(&own), Some(&path)), None);
        let listed = program(&other, 0o755);
        assert_eq!(find(Some(&own), Some(&path)), Some(listed.clone()));
        let beside = program(&own, 0o755);
        assert_eq!(find(Some(&own), Some(&path)), Some(beside));
        assert_eq!(find(None, Some(&path)), Some(listed));
    }

    #[cfg(unix)]
    #[test]
    fn the_shell_is_asked_only_from_the_finder() {
        let temp = tempfile::tempdir().unwrap();
        let shell = temp.path().join("shell");
        let write = |text: &str| {
            fs::write(&shell, format!("#!/bin/sh\n{text}\n")).unwrap();
            fs::set_permissions(&shell, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        };
        let bare = || Some(OsString::from(BARE));
        write("echo welcome; PATH=/tools/bin:$PATH; eval \"$2\"");
        let full = OsString::from(format!("/tools/bin:{BARE}"));
        assert_eq!(person_path(bare(), Some(shell.as_os_str())), Some(full));
        assert_eq!(person_path(Some("/own".into()), Some(shell.as_os_str())), Some("/own".into()));
        write("echo broken");
        assert_eq!(person_path(bare(), Some(shell.as_os_str())), bare());
        assert_eq!(person_path(bare(), None), bare());
    }

    #[test]
    fn relative_entries_folders_and_plain_files_are_not_programs() {
        let temp = tempfile::tempdir().unwrap();
        assert_eq!(find(None, Some(OsStr::new("."))), None);
        fs::create_dir_all(temp.path().join("a").join(NAME)).unwrap();
        assert_eq!(find(Some(&temp.path().join("a")), None), None);
        #[cfg(unix)]
        {
            program(&temp.path().join("b"), 0o644);
            assert_eq!(find(Some(&temp.path().join("b")), None), None);
        }
    }
}
