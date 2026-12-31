//! What lies on disk: folders, the lock that tells whether a session lives, `info.json`, names.

use std::{
    fs::{self, File, OpenOptions, TryLockError},
    hash::{BuildHasher, Hasher, RandomState},
    io::{self, Write},
    path::{Path, PathBuf},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use pahreba_contracts::{SessionInfo, SessionState};

use crate::{Context, Error};

pub const INFO: &str = "info.json";
pub const EVENTS: &str = "events.jsonl";
pub const LOCK: &str = "lock";
pub const EARLY_LOG: &str = "early.log";
const NAME_CHARS: usize = 60;

/// `~/.pahreba/sessions`.
pub fn default_folder() -> Result<PathBuf, Error> {
    let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" });
    let home = home.filter(|h| !h.is_empty()).ok_or(Error::NoHome)?;
    Ok(PathBuf::from(home).join(".pahreba").join("sessions"))
}

/// Unpredictable to anybody who does not read our memory: the hasher's keys come from the system.
pub fn random() -> u64 {
    let mut hasher = RandomState::new().build_hasher();
    hasher.write_u128(SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos());
    hasher.finish()
}

/// A new session id: ten hex digits.
#[must_use]
pub fn new_id() -> String {
    format!("{:010x}", random() & 0xff_ffff_ffff)
}

pub fn now_ms() -> u64 {
    let since = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    u64::try_from(since.as_millis()).unwrap_or(u64::MAX)
}

/// An id becomes a folder name, so it must not be able to leave the sessions folder.
pub fn session_dir(folder: &Path, id: &str) -> Result<PathBuf, Error> {
    let plain = |c: char| c.is_ascii_alphanumeric() || c == '-' || c == '_';
    if id.is_empty() || id.len() > 64 || !id.chars().all(plain) {
        return Err(Error::BadId);
    }
    Ok(folder.join(id))
}

/// Creates the folder if needed and makes sure that only we can enter it.
pub fn private_folder(path: &Path) -> io::Result<()> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(path)?;
    check_owner(path)?;
    #[cfg(unix)]
    fs::set_permissions(path, std::os::unix::fs::PermissionsExt::from_mode(0o700))?;
    Ok(())
}

/// A real folder (no link) that belongs to us.
fn check_owner(path: &Path) -> io::Result<()> {
    let meta = fs::symlink_metadata(path)?;
    #[cfg(unix)]
    let ours = std::os::unix::fs::MetadataExt::uid(&meta) == crate::sys::euid();
    #[cfg(windows)]
    let ours = true;
    if meta.is_dir() && ours { Ok(()) } else { Err(io::ErrorKind::PermissionDenied.into()) }
}

/// Like [`private_folder`], but changes nothing: others must already be shut out.
#[cfg(unix)]
pub fn check_private(path: &Path) -> io::Result<()> {
    check_owner(path)?;
    let mode = std::os::unix::fs::PermissionsExt::mode(&fs::symlink_metadata(path)?.permissions());
    if mode.trailing_zeros() >= 6 { Ok(()) } else { Err(io::ErrorKind::PermissionDenied.into()) }
}

/// Options for a file that only we can read.
pub fn private_file() -> OpenOptions {
    #[cfg_attr(windows, allow(unused_mut, reason = "only Unix sets a mode"))]
    let mut options = OpenOptions::new();
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options
}

/// Replaces a file in one step, so that a reader never sees half of it.
pub fn write_private(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let new = path.with_extension(format!("new-{}", std::process::id()));
    let mut file = private_file().write(true).create(true).truncate(true).open(&new)?;
    file.write_all(bytes)?;
    drop(file);
    let mut tries = 0;
    loop {
        match fs::rename(&new, path) {
            // Windows refuses while somebody reads the old file.
            Err(_) if tries < 50 => tries += 1,
            done => return done,
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

pub fn write_info(dir: &Path, info: &SessionInfo) -> io::Result<()> {
    write_private(&dir.join(INFO), &serde_json::to_vec(info)?)
}

fn read_info(dir: &Path) -> Option<SessionInfo> {
    serde_json::from_slice(&fs::read(dir.join(INFO)).ok()?).ok()
}

fn lock_file(dir: &Path) -> io::Result<File> {
    private_file().read(true).write(true).create(true).truncate(false).open(dir.join(LOCK))
}

/// The lock of a session process. The system frees it when the process ends, however it ends.
pub fn hold_lock(dir: &Path) -> io::Result<File> {
    let file = lock_file(dir)?;
    let mut tries = 0;
    loop {
        match file.try_lock() {
            Ok(()) => return Ok(file),
            // Someone who looks whether we live holds it for a moment.
            Err(TryLockError::WouldBlock) if tries < 100 => tries += 1,
            Err(error) => return Err(error.into()),
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// Is a process still holding the session? When that cannot be found out, the answer is yes, so that
/// nothing gets removed.
pub fn is_held(dir: &Path) -> bool {
    match File::open(dir.join(LOCK)) {
        // A shared lock, so that two readers do not take each other for the session.
        Ok(file) => file.try_lock_shared().is_err(),
        Err(error) => error.kind() != io::ErrorKind::NotFound,
    }
}

/// The info of a session, with `Lost` when its process is gone without a last word.
pub fn load(dir: &Path) -> Option<SessionInfo> {
    // The lock first: a session writes its last state before it lets go.
    let held = is_held(dir);
    let mut info = read_info(dir)?;
    if !held && info.state.is_live() {
        info.state = SessionState::Lost;
    }
    Some(info)
}

/// The info of a session for the process that holds its lock. Whatever it says, the session is over.
pub fn load_ended(dir: &Path) -> Option<SessionInfo> {
    read_info(dir)
}

/// All sessions, oldest first. Folders without a readable info are not sessions yet.
pub fn list(folder: &Path) -> Result<Vec<SessionInfo>, Error> {
    let entries = match fs::read_dir(folder) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error).context("read the list of sessions"),
    };
    let mut all: Vec<SessionInfo> = entries
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let info = load(&entry.path())?;
            // The id decides which folder is used later, so the two must agree.
            (entry.file_name().to_str() == Some(info.id.as_str())).then_some(info)
        })
        .collect();
    all.sort_by(|a, b| (a.started_ms, &a.id).cmp(&(b.started_ms, &b.id)));
    Ok(all)
}

/// Characters that hide or reorder what a person reads.
fn hidden(c: char) -> bool {
    c.is_control()
        || matches!(c, '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{2069}' | '\u{feff}')
}

/// One line without control characters, at most `max` characters.
pub fn clean(text: &str, max: usize) -> String {
    let line: String = text.chars().map(|c| if c.is_whitespace() { ' ' } else { c }).filter(|c| !hidden(*c)).collect();
    line.trim().chars().take(max).collect::<String>().trim_end().to_owned()
}

/// Held while a name is chosen and written, so that two sessions cannot take the same one.
pub fn lock_names(folder: &Path) -> io::Result<File> {
    let file = private_file().read(true).write(true).create(true).truncate(false).open(folder.join(".names"))?;
    file.lock()?;
    Ok(file)
}

/// "fix tests", "fix tests 2", ... among all sessions except `own`.
pub fn unique_name(folder: &Path, wanted: &str, own: &str) -> Result<String, Error> {
    let mut base = clean(wanted, NAME_CHARS);
    if base.is_empty() {
        "session".clone_into(&mut base);
    }
    let taken: Vec<String> = list(folder)?.into_iter().filter(|s| s.id != own).map(|s| s.name).collect();
    let mut name = base.clone();
    let mut number = 1_u32;
    while taken.contains(&name) {
        number += 1;
        let suffix = format!(" {number}");
        name = clean(&base, NAME_CHARS - suffix.len()) + &suffix;
    }
    Ok(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_is_one_clean_short_line() {
        assert_eq!(clean("  fix\ntests\u{1b}[31m \u{202e}now\u{7}  ", 60), "fix tests[31m now");
        assert_eq!(clean(&"é".repeat(100), 60).chars().count(), 60);
    }

    #[test]
    fn an_id_cannot_leave_the_folder() {
        let folder = Path::new("/f");
        for bad in ["", "..", "a/b", "../x", "a.b", &"a".repeat(65)] {
            assert!(session_dir(folder, bad).is_err(), "{bad}");
        }
        assert!(session_dir(folder, &new_id()).is_ok());
    }
}
