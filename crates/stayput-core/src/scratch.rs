//! A folder for the temporary files of one task or one program.

use std::{fs, io, path::Path};

use tempfile::TempDir;

/// Removed when dropped, also when a program closed folders in it for its owner.
#[derive(Debug)]
pub struct Scratch(TempDir);

impl Scratch {
    /// # Errors
    /// When the system gives no temporary folder.
    pub fn new() -> io::Result<Self> {
        tempfile::Builder::new().prefix("stayput-").tempdir().map(Self)
    }

    #[must_use]
    pub fn path(&self) -> &Path {
        self.0.path()
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        if fs::remove_dir_all(self.path()).is_err() {
            open_folders(self.path());
            // Tried again when the inner folder is dropped, right after this.
        }
    }
}

/// Gives the owner their rights to every folder below. Links are not followed.
fn open_folders(top: &Path) {
    let mut folders = vec![top.to_path_buf()];
    while let Some(folder) = folders.pop() {
        if crate::files::set_mode(&folder, 0o700).is_err() {
            // Slow, so only where it is needed. What still fails stays on the disk; nothing depends on it.
            crate::files::clear_locks(&folder);
            let _ = crate::files::set_mode(&folder, 0o700);
        }
        let Ok(entries) = fs::read_dir(&folder) else { continue };
        let inner = entries.flatten().filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()));
        folders.extend(inner.map(|entry| entry.path()));
    }
}

#[cfg(all(test, unix))]
#[allow(clippy::unwrap_used, reason = "a failed step must fail the test")]
mod tests {
    use std::os::unix::fs::PermissionsExt as _;

    use super::*;

    #[test]
    fn a_closed_folder_is_removed_and_a_link_out_of_it_is_not_followed() {
        let outside = tempfile::tempdir().unwrap();
        fs::set_permissions(outside.path(), fs::Permissions::from_mode(0o500)).unwrap();
        let scratch = Scratch::new().unwrap();
        let path = scratch.path().to_path_buf();
        fs::create_dir_all(path.join("a/b")).unwrap();
        fs::write(path.join("a/b/data"), "x").unwrap();
        std::os::unix::fs::symlink(outside.path(), path.join("a/link")).unwrap();
        for closed in ["a/b", "a"] {
            fs::set_permissions(path.join(closed), fs::Permissions::from_mode(0o000)).unwrap();
        }
        drop(scratch);
        assert!(!path.exists());
        assert_eq!(fs::metadata(outside.path()).unwrap().permissions().mode() & 0o777, 0o500);
    }
}
