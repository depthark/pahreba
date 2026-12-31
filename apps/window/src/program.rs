//! Where the `vatra` program is: next to this one (as in a bundle), then on the `PATH`.

use std::{
    ffi::OsStr,
    path::{Path, PathBuf},
};

pub const NAME: &str = if cfg!(windows) { "vatra.exe" } else { "vatra" };

/// Entries of `PATH` that are not absolute are skipped: they would run whatever lies in the current
/// folder.
#[must_use]
pub fn find(own_folder: Option<&Path>, path: Option<&OsStr>) -> Option<PathBuf> {
    let listed = path.into_iter().flat_map(std::env::split_paths).filter(|folder| folder.is_absolute());
    own_folder.map(Path::to_owned).into_iter().chain(listed).map(|folder| folder.join(NAME)).find(|file| runs(file))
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
