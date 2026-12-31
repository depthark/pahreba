//! Locks of running tasks, so that `pahreba stop` finds them. A process id alone is not enough: the
//! system reuses ids, so the start time of the process is compared too.

use std::{
    fs::{self, File, OpenOptions},
    io,
    path::Path,
    process::Command,
    thread,
    time::{Duration, Instant},
};

/// Takes the lock. The system frees it when the file is closed, also after `kill -9`.
pub(crate) fn try_lock(path: &Path) -> io::Result<Option<File>> {
    let mut options = OpenOptions::new();
    options.create(true).truncate(false).read(true).write(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let file = options.open(path)?;
    match file.try_lock() {
        Ok(()) => Ok(Some(file)),
        Err(fs::TryLockError::WouldBlock) => Ok(None),
        Err(fs::TryLockError::Error(error)) => Err(error),
    }
}

/// Holds a folder for one task. Taken when no other task works in it, above it or below it.
pub(crate) fn hold_folder(run: &Path, folder: &Path) -> io::Result<Option<File>> {
    let shown = folder.to_string_lossy();
    let name = crate::files::hex(&crate::files::hash(shown.as_bytes()));
    let own = run.join(name).with_extension("folder");
    let Some(lock) = try_lock(&own)? else { return Ok(None) };
    // Written before the others are looked at: of two tasks that start together, at most one goes on.
    let note = own.with_extension("path");
    fs::write(&note, shown.as_bytes())?;
    crate::files::set_mode(&note, 0o600)?;
    for entry in fs::read_dir(run)? {
        let other = entry?.path();
        if other == note || other.extension().is_none_or(|ending| ending != "path") {
            continue;
        }
        let path = fs::read_to_string(&other)?;
        let near = Path::new(&path).starts_with(&*shown) || Path::new(&*shown).starts_with(&path);
        if near && is_held(&other.with_extension("folder")) {
            return Ok(None);
        }
    }
    Ok(Some(lock))
}

pub(crate) fn is_held(path: &Path) -> bool {
    path.exists() && matches!(try_lock(path), Ok(None))
}

/// Who holds the lock. Kept beside it, because Windows does not let others read a locked file.
pub(crate) fn write_owner(path: &Path) -> io::Result<()> {
    let pid = std::process::id();
    fs::write(path, format!("{pid}\n{}", start_time(pid).unwrap_or_default()))?;
    crate::files::set_mode(path, 0o600)
}

#[cfg(target_os = "linux")]
pub(crate) fn start_time(pid: u32) -> Option<String> {
    let stat = fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    // The name in brackets may hold spaces; the start time is the 20th field after it.
    stat.rsplit_once(')')?.1.split_whitespace().nth(19).map(str::to_owned)
}

#[cfg(all(unix, not(target_os = "linux")))]
pub(crate) fn start_time(pid: u32) -> Option<String> {
    let out =
        Command::new("/bin/ps").env("LC_ALL", "C").args(["-o", "lstart=", "-p", &pid.to_string()]).output().ok()?;
    let text = String::from_utf8_lossy(&out.stdout).trim().to_owned();
    (!text.is_empty()).then_some(text)
}

#[cfg(windows)]
pub(crate) fn start_time(pid: u32) -> Option<String> {
    let script = format!("(Get-Process -Id {pid}).StartTime.ToFileTimeUtc()");
    let out = Command::new("powershell").args(["-NoProfile", "-Command", &script]).output().ok()?;
    let text = String::from_utf8_lossy(&out.stdout).trim().to_owned();
    (!text.is_empty()).then_some(text)
}

#[cfg(unix)]
fn kill(pid: u32, force: bool) {
    let signal = if force { "-KILL" } else { "-TERM" };
    let _ = Command::new("/bin/kill").args([signal, &pid.to_string()]).status();
}

#[cfg(windows)]
fn kill(pid: u32, _force: bool) {
    let _ = Command::new("taskkill").args(["/PID", &pid.to_string(), "/T", "/F"]).output();
}

fn owner(path: &Path) -> Option<(u32, String)> {
    let text = fs::read_to_string(path).ok()?;
    let (pid, start) = text.split_once('\n')?;
    Some((pid.parse().ok()?, start.to_owned()))
}

/// Stops the holder of `lock` if it is the process written in `pid_file`. Says whether it stopped.
pub(crate) fn stop(lock: &Path, pid_file: &Path) -> bool {
    let Some((pid, start)) = owner(pid_file) else { return false };
    let is_that_process = !start.is_empty() && start_time(pid).as_ref() == Some(&start);
    if !is_held(lock) || pid == std::process::id() || !is_that_process {
        return false;
    }
    for force in [false, true] {
        kill(pid, force);
        let until = Instant::now() + Duration::from_secs(2);
        while Instant::now() < until {
            if !is_held(lock) {
                return true;
            }
            thread::sleep(Duration::from_millis(20));
        }
    }
    false
}

#[cfg(all(test, unix))]
#[allow(clippy::unwrap_used, reason = "a failed step must fail the test")]
mod tests {
    use super::*;

    /// A child that holds a lock through an inherited descriptor, as a running task would.
    fn holder(lock: &Path) -> std::process::Child {
        let file = try_lock(lock).unwrap().unwrap();
        Command::new("/bin/sleep").arg("30").stdin(file).spawn().unwrap()
    }

    #[test]
    fn a_reused_process_id_is_never_killed() {
        let dir = tempfile::tempdir().unwrap();
        let (lock, pid_file) = (dir.path().join("t.lock"), dir.path().join("t.pid"));
        let mut child = holder(&lock);
        fs::write(&pid_file, format!("{}\nanother start time", child.id())).unwrap();
        assert!(!stop(&lock, &pid_file));
        assert!(child.try_wait().unwrap().is_none(), "a process with another start time was killed");

        fs::write(&pid_file, format!("{}\n{}", child.id(), start_time(child.id()).unwrap())).unwrap();
        let waiter = thread::spawn(move || child.wait().unwrap());
        assert!(stop(&lock, &pid_file));
        assert!(!waiter.join().unwrap().success());
    }
}
