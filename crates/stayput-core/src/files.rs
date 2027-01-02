//! File access that does not follow a link somebody put in place after the check.

use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read as _, Write as _},
    path::Path,
};

use sha2::{Digest as _, Sha256};
use stayput_contracts::Hash;
use stayput_guard::StopFlag;

pub(crate) fn hash(bytes: &[u8]) -> Hash {
    Sha256::digest(bytes).into()
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Hashes a file without holding it in memory.
pub(crate) fn hash_file(path: &Path) -> io::Result<Hash> {
    hash_while(path, u64::MAX, &StopFlag::default())
}

/// Like [`hash_file`], but gives up when the file holds more than `most` bytes or the person asks
/// to stop.
pub(crate) fn hash_while(path: &Path, most: u64, stop: &StopFlag) -> io::Result<Hash> {
    let mut left = most;
    let mut file = open_nofollow(path)?;
    let mut hasher = Sha256::new();
    let mut buffer = [0u8; 64 * 1024];
    loop {
        if stop.is_stopped() {
            return Err(io::Error::other("stopped"));
        }
        match file.read(&mut buffer)? {
            0 => return Ok(hasher.finalize().into()),
            read => {
                left = left.checked_sub(read as u64).ok_or_else(|| io::Error::other("the file grew"))?;
                hasher.update(buffer.get(..read).unwrap_or_default());
            }
        }
    }
}

/// Opens a regular file for reading. A symbolic link as the last part is an error, and a pipe or
/// device cannot block Stayput.
pub(crate) fn open_nofollow(path: &Path) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt as _;
        // FILE_FLAG_OPEN_REPARSE_POINT: open the link itself, which the check below refuses.
        options.custom_flags(0x0020_0000);
    }
    let file = options.open(path)?;
    if !file.metadata()?.is_file() {
        return Err(io::Error::other("not a regular file"));
    }
    Ok(file)
}

/// Is the open file the one the path names now? Catches a swapped parent folder.
#[cfg(unix)]
pub(crate) fn same_file(file: &File, path: &Path) -> io::Result<bool> {
    use std::os::unix::fs::MetadataExt as _;
    let (open, named) = (file.metadata()?, fs::symlink_metadata(path)?);
    Ok(open.dev() == named.dev() && open.ino() == named.ino())
}

#[cfg(windows)]
pub(crate) fn same_file(file: &File, path: &Path) -> io::Result<bool> {
    use winapi_util::file::information;
    let (open, named) = (information(file)?, information(&open_nofollow(path)?)?);
    Ok(open.volume_serial_number() == named.volume_serial_number() && open.file_index() == named.file_index())
}

/// What [`mode_of`] says about a file and a folder that Stayput makes.
pub(crate) const NEW_FILE: u32 = if cfg!(unix) { 0o644 } else { 0 };
pub(crate) const NEW_FOLDER: u32 = if cfg!(unix) { 0o755 } else { 0 };

/// How many names an open file has.
pub(crate) fn names_of_open(file: &File) -> io::Result<u64> {
    #[cfg(unix)]
    return file.metadata().map(|meta| std::os::unix::fs::MetadataExt::nlink(&meta));
    #[cfg(windows)]
    return winapi_util::file::information(file).map(|info| info.number_of_links());
}

/// How many names the file at this path has.
#[cfg(unix)]
pub(crate) fn names_of(path: &Path) -> io::Result<u64> {
    use std::os::unix::fs::MetadataExt as _;
    fs::symlink_metadata(path).map(|meta| meta.nlink())
}

#[cfg(windows)]
pub(crate) fn names_of(path: &Path) -> io::Result<u64> {
    names_of_open(&File::open(path)?)
}

#[cfg(unix)]
pub(crate) fn mode_of(meta: &fs::Metadata) -> u32 {
    use std::os::unix::fs::PermissionsExt as _;
    meta.permissions().mode() & 0o7777
}

#[cfg(not(unix))]
pub(crate) fn mode_of(meta: &fs::Metadata) -> u32 {
    u32::from(meta.permissions().readonly())
}

#[cfg(unix)]
pub(crate) fn set_mode(path: &Path, mode: u32) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt as _;
    fs::set_permissions(path, fs::Permissions::from_mode(mode))
}

#[cfg(not(unix))]
pub(crate) fn set_mode(_path: &Path, _mode: u32) -> io::Result<()> {
    Ok(())
}

/// Removes file flags such as `uchg` and access lists, which stop even the owner. A command of the
/// user's own may set them. Elsewhere only an administrator can.
pub(crate) fn clear_locks(path: &Path) {
    #[cfg(target_os = "macos")]
    for (program, what) in [("/usr/bin/chflags", "nouchg,nouappnd"), ("/bin/chmod", "-N")] {
        use std::process::{Command, Stdio};
        let mut command = Command::new(program);
        command.arg("-h").arg(what).arg(path).env_clear();
        // What still fails is seen by the next step.
        let _ = command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status();
    }
    #[cfg(not(target_os = "macos"))]
    let _ = path;
}

/// Writes a new file that must not exist yet, and makes it durable.
pub(crate) fn write_new(path: &Path, bytes: &[u8], mode: u32) -> io::Result<()> {
    let mut file = OpenOptions::new().write(true).create_new(true).open(path)?;
    file.write_all(bytes)?;
    set_mode(path, mode)?;
    file.sync_all()
}

/// Makes a rename or a new name in `folder` durable.
pub(crate) fn sync_folder(folder: &Path) -> io::Result<()> {
    #[cfg(unix)]
    File::open(folder)?.sync_all()?;
    #[cfg(not(unix))]
    let _ = folder;
    Ok(())
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn links_and_pipes_are_not_opened() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("real"), "x").unwrap();
        std::os::unix::fs::symlink("real", dir.path().join("link")).unwrap();
        assert!(open_nofollow(&dir.path().join("real")).is_ok());
        assert!(open_nofollow(&dir.path().join("link")).is_err());
        assert!(open_nofollow(dir.path()).is_err());
    }
}
