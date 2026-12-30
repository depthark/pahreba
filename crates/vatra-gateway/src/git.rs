//! The changes of a folder since its last commit, from a repository we do not trust.
//!
//! The settings of a repository can name programs that git runs: filters, external diffs, text
//! converters, a file system monitor, hooks, a pager. So git never reads them while it looks at
//! files. It works in a repository of our own, made for one question, that borrows only the objects,
//! the index and the last commit of the real one. System and user settings are switched off, and
//! submodules, which have settings of their own, are not entered.

use std::{
    ffi::OsStr,
    fs::{self, File},
    io::{Read, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

use vatra_contracts::gateway::GatewayError;

use crate::{
    devices::{private_folder, secret},
    files::{Root, text_of},
};

const MAX_DIFF: usize = 2 * 1024 * 1024;
const MAX_NAMES: usize = 4 * 1024 * 1024;
const MAX_INDEX: u64 = 64 * 1024 * 1024;
const TIME: Duration = Duration::from_secs(20);
/// Paths given to git at once, below the limit of an argument list.
const BATCH: usize = 200;

#[cfg(unix)]
const NOWHERE: &str = "/dev/null";
#[cfg(windows)]
const NOWHERE: &str = "NUL";

struct Repo {
    top: PathBuf,
    git: PathBuf,
    /// Where objects and `info/exclude` are: another folder than `git` in a linked worktree.
    common: PathBuf,
}

/// Finds the repository that holds the folder. A `.git` that leads elsewhere counts only when the
/// other side points back (a linked worktree), so that a folder cannot borrow a foreign history.
fn find(folder: &Path) -> Option<Repo> {
    let top = folder.ancestors().find(|a| fs::symlink_metadata(a.join(".git")).is_ok())?;
    let dot = top.join(".git");
    let meta = fs::symlink_metadata(&dot).ok()?;
    let git = if meta.is_dir() {
        dot.clone()
    } else if meta.is_file() && meta.len() < 4096 {
        let text = fs::read_to_string(&dot).ok()?;
        let git = fs::canonicalize(top.join(text.trim().strip_prefix("gitdir:")?.trim())).ok()?;
        let back = fs::read_to_string(git.join("gitdir")).ok()?;
        (fs::canonicalize(back.trim()).ok()? == fs::canonicalize(&dot).ok()?).then_some(git)?
    } else {
        return None;
    };
    let common = match fs::read_to_string(git.join("commondir")) {
        Ok(text) => fs::canonicalize(git.join(text.trim())).ok()?,
        Err(_) => git.clone(),
    };
    Some(Repo { top: top.to_owned(), git, common })
}

/// `git` from an absolute entry of `PATH` that does not lie in the folder we look at.
fn program(folder: &Path) -> Option<PathBuf> {
    let name = if cfg!(windows) { "git.exe" } else { "git" };
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .filter(|entry| entry.is_absolute())
        .map(|entry| entry.join(name))
        .find(|file| fs::canonicalize(file).is_ok_and(|real| real.is_file() && !real.starts_with(folder)))
}

/// A folder that is removed again.
struct Scratch(PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        drop(fs::remove_dir_all(&self.0));
    }
}

struct Git {
    program: PathBuf,
    scratch: Scratch,
    deadline: Instant,
}

impl Git {
    /// git with nothing from the person, the computer or the environment of the gateway.
    fn command(&self) -> Command {
        let mut command = Command::new(&self.program);
        command.env_clear();
        for keep in ["PATH", "SystemRoot", "TMPDIR", "TEMP"] {
            if let Some(value) = std::env::var_os(keep) {
                command.env(keep, value);
            }
        }
        command
            .env("HOME", &self.scratch.0)
            .env("XDG_CONFIG_HOME", &self.scratch.0)
            .env("LC_ALL", "C")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", NOWHERE)
            .env("GIT_ATTR_NOSYSTEM", "1")
            .env("GIT_OPTIONAL_LOCKS", "0")
            .env("GIT_NO_LAZY_FETCH", "1")
            .env("GIT_NO_REPLACE_OBJECTS", "1")
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("GIT_PAGER", "cat")
            .current_dir(&self.scratch.0);
        for setting in [
            "core.fsmonitor=false",
            "core.pager=cat",
            "core.quotePath=false",
            "protocol.allow=never",
            "diff.ignoreSubmodules=all",
            "submodule.recurse=false",
        ] {
            command.args(["-c", setting]);
        }
        for setting in ["core.hooksPath", "core.attributesFile", "core.excludesFile"] {
            command.args(["-c", &format!("{setting}={NOWHERE}")]);
        }
        // As git would set them up itself in a repository on these systems.
        if cfg!(any(target_os = "macos", windows)) {
            command.args(["-c", "core.ignorecase=true", "-c", "core.precomposeunicode=true"]);
        }
        command
    }

    /// The command in our own repository that borrows from the real one.
    fn here(&self, repo: &Repo) -> Command {
        let mut command = self.command();
        command
            .env("GIT_DIR", &self.scratch.0)
            .env("GIT_WORK_TREE", &repo.top)
            .env("GIT_INDEX_FILE", self.scratch.0.join("index"))
            .env("GIT_OBJECT_DIRECTORY", repo.common.join("objects"))
            .current_dir(&repo.top);
        command
    }

    /// Runs to the end, the size limit or the time limit. `true` when the output was cut.
    fn run(&self, mut command: Command, limit: usize) -> Result<(Vec<u8>, bool), GatewayError> {
        command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
        let mut child = command.spawn().map_err(|_| GatewayError::Failed)?;
        let Some(output) = child.stdout.take() else { return Err(GatewayError::Failed) };
        let (done, read) = mpsc::channel();
        let reader = thread::Builder::new().spawn(move || {
            let mut bytes = Vec::new();
            let fine = output.take(limit as u64 + 1).read_to_end(&mut bytes).is_ok();
            drop(done.send(fine.then_some(bytes)));
        });
        let bytes = reader
            .ok()
            .and_then(|_| read.recv_timeout(self.deadline.saturating_duration_since(Instant::now())).ok())
            .flatten();
        let cut = bytes.as_ref().is_some_and(|b| b.len() > limit);
        if bytes.is_none() || cut {
            drop(child.kill());
        }
        let status = child.wait().map_err(|_| GatewayError::Failed)?;
        let mut bytes = bytes.ok_or(GatewayError::Failed)?;
        bytes.truncate(limit);
        if cut || status.success() { Ok((bytes, cut)) } else { Err(GatewayError::Failed) }
    }

    /// The last commit, `None` before the first one, and whether the repository uses SHA-256.
    fn head(&self, repo: &Repo) -> Result<(Option<String>, bool), GatewayError> {
        let mut command = self.command();
        command.arg("--git-dir").arg(&repo.git).args(["rev-parse", "--show-object-format"]);
        let (format, _) = self.run(command, 64)?;
        let mut command = self.command();
        command.arg("--git-dir").arg(&repo.git).args(["rev-parse", "--verify", "--quiet", "HEAD^{commit}"]);
        let head = self.run(command, 128).ok();
        let head = head.map(|(bytes, _)| String::from_utf8_lossy(&bytes).trim().to_owned());
        Ok((head, format.starts_with(b"sha256")))
    }

    fn write(&self, name: &str, text: &str) -> Result<(), GatewayError> {
        fs::write(self.scratch.0.join(name), text).map_err(|_| GatewayError::Failed)
    }

    fn set_up(&self, head: Option<&str>, sha256: bool) -> Result<(), GatewayError> {
        fs::create_dir(self.scratch.0.join("refs")).map_err(|_| GatewayError::Failed)?;
        self.write("HEAD", &format!("{}\n", head.unwrap_or("ref: refs/heads/none")))?;
        let format = if sha256 {
            "[core]\n\trepositoryformatversion = 1\n[extensions]\n\tobjectformat = sha256\n"
        } else {
            "[core]\n\trepositoryformatversion = 0\n"
        };
        self.write("config", format)
    }

    /// A copy of the real index, with its time: git compares file times with it.
    fn copy_index(&self, repo: &Repo) -> bool {
        let copy = || -> std::io::Result<()> {
            let real = repo.git.join("index");
            let meta = fs::symlink_metadata(&real)?;
            if !meta.is_file() || meta.len() > MAX_INDEX {
                return Err(std::io::ErrorKind::InvalidData.into());
            }
            let mut to = File::create(self.scratch.0.join("index"))?;
            to.write_all(&fs::read(&real)?)?;
            to.set_times(fs::FileTimes::new().set_modified(meta.modified()?))
        };
        copy().is_ok()
    }

    fn fresh_index(&self, repo: &Repo) -> Result<(), GatewayError> {
        drop(fs::remove_file(self.scratch.0.join("index")));
        let mut command = self.here(repo);
        command.args(["read-tree", "HEAD"]);
        self.run(command, MAX_NAMES).map(drop)
    }

    fn names(&self, command: Command) -> Result<Vec<String>, GatewayError> {
        let (bytes, cut) = self.run(command, MAX_NAMES)?;
        if cut {
            return Err(GatewayError::Failed);
        }
        let names = bytes.split(|b| *b == 0).filter(|n| !n.is_empty());
        Ok(names.filter_map(|n| std::str::from_utf8(n).ok()).map(str::to_owned).collect())
    }
}

/// Arguments that keep every diff free of programs and submodules.
const DIFF: [&str; 6] = ["diff", "--no-ext-diff", "--no-textconv", "--no-renames", "--no-color", "--ignore-submodules=all"];

/// What the diff works with: the folder of the session inside the repository.
struct Scope<'a> {
    git: &'a Git,
    repo: &'a Repo,
    root: &'a Root,
    /// Empty, or the folder of the session below the top, with `/` at the end.
    prefix: String,
}

impl Scope<'_> {
    fn spec(&self, name: &str) -> String {
        format!(":(literal){}{name}", self.prefix)
    }

    fn whole(&self) -> String {
        if self.prefix.is_empty() { ".".to_owned() } else { format!(":(literal){}", self.prefix) }
    }

    fn diff(&self) -> Command {
        let mut command = self.git.here(self.repo);
        command.args(DIFF);
        if !self.prefix.is_empty() {
            command.arg(format!("--relative={}", self.prefix));
        }
        command
    }

    /// Tracked files that differ, relative to the folder of the session.
    fn changed(&self) -> Result<Vec<String>, GatewayError> {
        let mut command = self.diff();
        command.args(["--name-only", "-z", "HEAD", "--"]).arg(self.whole());
        self.git.names(command)
    }

    /// New files that are not ignored, relative to the folder of the session.
    fn untracked(&self) -> Result<Vec<String>, GatewayError> {
        let mut command = self.git.here(self.repo);
        command.args(["ls-files", "-z", "--full-name", "--others", "--exclude-standard"]);
        let exclude = self.repo.common.join("info/exclude");
        if exclude.is_file() {
            command.arg(OsStr::new("--exclude-from")).arg(exclude);
        }
        command.arg("--").arg(self.whole());
        let names = self.git.names(command)?;
        Ok(names.iter().filter_map(|n| n.strip_prefix(&self.prefix)).map(str::to_owned).collect())
    }

    /// May the content of this changed path be shown? A deleted file is judged by its name.
    fn shown(&self, name: &str) -> bool {
        let path = self.root.path.join(name);
        match fs::symlink_metadata(&path) {
            // A link shows only where it leads, as text.
            Ok(meta) if meta.is_file() => {
                #[cfg(unix)]
                if std::os::unix::fs::MetadataExt::nlink(&meta) > 1 {
                    return false;
                }
                self.root.resolve(name).is_ok()
            }
            _ => vatra_guard::classify(name) != vatra_contracts::PathClass::Secret,
        }
    }

    /// A new file in the form of a diff. Links and what is not text are only named.
    fn added(&self, name: &str) -> Option<String> {
        if !fs::symlink_metadata(self.root.path.join(name)).ok()?.is_file() {
            return None;
        }
        let (bytes, size) = self.root.read(name).ok()?;
        let head = format!("diff --git a/{name} b/{name}\nnew file mode 100644\n");
        let cut = size > bytes.len() as u64;
        let Some(text) = text_of(bytes, cut) else {
            return Some(format!("{head}Binary files /dev/null and b/{name} differ\n"));
        };
        if text.is_empty() {
            return Some(head);
        }
        let mut out = format!("{head}--- /dev/null\n+++ b/{name}\n@@ -0,0 +1,{} @@\n", text.lines().count());
        for line in text.split_inclusive('\n') {
            out.push('+');
            out.push_str(line);
        }
        if !text.ends_with('\n') {
            out.push_str("\n\\ No newline at end of file\n");
        }
        Some(out)
    }
}

/// Adds as much as fits. `true` when something was left out.
fn add(diff: &mut String, more: &str) -> bool {
    let room = MAX_DIFF - diff.len();
    if more.len() <= room {
        diff.push_str(more);
        return false;
    }
    let end = (0..=room).rev().find(|at| more.is_char_boundary(*at)).unwrap_or(0);
    diff.push_str(&more[..end]);
    true
}

fn collect(scope: &Scope<'_>, born: bool) -> Result<(String, bool), GatewayError> {
    let mut diff = String::new();
    if born {
        let changed = match scope.changed() {
            Ok(changed) => changed,
            // A split or unusual index: build our own from the commit.
            Err(_) => {
                scope.git.fresh_index(scope.repo)?;
                scope.changed()?
            }
        };
        let changed: Vec<String> = changed.into_iter().filter(|n| scope.shown(n)).collect();
        for batch in changed.chunks(BATCH) {
            let mut command = scope.diff();
            command.args(["HEAD", "--"]).args(batch.iter().map(|n| scope.spec(n)));
            let (bytes, cut) = scope.git.run(command, MAX_DIFF - diff.len())?;
            if add(&mut diff, &String::from_utf8_lossy(&bytes)) || cut {
                return Ok((diff, true));
            }
        }
    }
    for name in scope.untracked()? {
        if scope.shown(&name)
            && let Some(more) = scope.added(&name)
            && add(&mut diff, &more)
        {
            return Ok((diff, true));
        }
    }
    Ok((diff, false))
}

/// The unified diff of the folder against the last commit, with new files, at most 2 MB.
pub fn changes(root: &Root, own_folder: &Path) -> Result<(String, bool), GatewayError> {
    let repo = find(&root.path).ok_or(GatewayError::BadFolder)?;
    let below = root.path.strip_prefix(&repo.top).map_err(|_| GatewayError::BadFolder)?;
    let below = below.to_str().ok_or(GatewayError::BadFolder)?.replace('\\', "/");
    let prefix = if below.is_empty() { below } else { format!("{below}/") };
    let scratch = own_folder.join(format!("git-{}", secret(8).map_err(|_| GatewayError::Failed)?));
    private_folder(&scratch).map_err(|_| GatewayError::Failed)?;
    let scratch = Scratch(fs::canonicalize(&scratch).map_err(|_| GatewayError::Failed)?);
    let git = Git {
        program: program(&repo.top).ok_or(GatewayError::Failed)?,
        scratch,
        deadline: Instant::now() + TIME,
    };
    let (head, sha256) = git.head(&repo)?;
    git.set_up(head.as_deref(), sha256)?;
    if head.is_some() && !git.copy_index(&repo) {
        git.fresh_index(&repo)?;
    }
    collect(&Scope { git: &git, repo: &repo, root, prefix }, head.is_some())
}
