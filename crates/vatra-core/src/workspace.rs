//! The one folder a task works in.

use std::{
    cell::RefCell,
    fs::{self, File},
    io,
    path::{Component, Path, PathBuf},
    rc::Rc,
    time::{Duration, Instant},
};

use vatra_contracts::{PathClass, Root, Target};
use vatra_guard::{StopFlag, classify};

use crate::files::{open_nofollow, same_file};

#[derive(Clone, Debug)]
pub struct Workspace {
    root: PathBuf,
    secrets: RefCell<Option<Found>>,
    /// Of the task that works in the folder now, for tools that take long.
    stop: RefCell<StopFlag>,
}

/// The last look for secret links. It is used again only for a moment: looking through a large folder
/// before every step would take longer than the step.
#[derive(Clone, Debug)]
struct Found {
    until: Instant,
    targets: Rc<Vec<(PathBuf, String)>>,
}

const LONGEST_USE: Duration = Duration::from_secs(5);

impl Workspace {
    /// # Errors
    /// When the folder does not exist or cannot be opened.
    pub fn open(root: &Path) -> io::Result<Self> {
        Ok(Self { root: root.canonicalize()?, secrets: RefCell::new(None), stop: RefCell::default() })
    }

    pub(crate) fn set_stop(&self, stop: &StopFlag) {
        *self.stop.borrow_mut() = stop.clone();
    }

    pub(crate) fn stop_flag(&self) -> StopFlag {
        self.stop.borrow().clone()
    }

    #[must_use]
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Follows symbolic links to the real file and says whether it is inside the workspace.
    ///
    /// # Errors
    /// When the file does not exist or cannot be opened.
    pub fn resolve(&self, path: &str) -> io::Result<Target> {
        let real = self.root.join(path).canonicalize()?;
        let links = link_count(&real)?;
        self.target(path, real, links)
    }

    /// Is this target still the file it was? The name it was asked under does not matter here.
    pub(crate) fn unchanged(&self, target: &Target) -> bool {
        self.resolve_new(&target.path.to_string_lossy())
            .is_ok_and(|now| now.path == target.path && now.root == target.root && now.links == target.links)
    }

    /// The places that links with a secret name point to, each with the name of the link. Their
    /// content is secret under any name, as in the sandbox.
    ///
    /// The answer is kept for ten times as long as it took, five seconds at most, and forgotten after
    /// every step that changes files. Only a link that the person makes in that moment can be missed.
    pub(crate) fn secret_targets(&self) -> io::Result<Rc<Vec<(PathBuf, String)>>> {
        let start = Instant::now();
        if let Some(found) = self.secrets.borrow().as_ref().filter(|found| start < found.until) {
            return Ok(Rc::clone(&found.targets));
        }
        let targets = Rc::new(self.find_secret_targets()?);
        let until = Instant::now() + (start.elapsed() * 10).min(LONGEST_USE);
        *self.secrets.borrow_mut() = Some(Found { until, targets: Rc::clone(&targets) });
        Ok(targets)
    }

    /// After a step that may have made or removed links.
    pub(crate) fn files_changed(&self) {
        self.secrets.borrow_mut().take();
    }

    fn find_secret_targets(&self) -> io::Result<Vec<(PathBuf, String)>> {
        let mut found = Vec::new();
        let mut folders = vec![self.root.clone()];
        let mut seen = 0;
        while let Some(folder) = folders.pop() {
            // A folder that cannot be listed has no links that can be read through.
            let Ok(entries) = fs::read_dir(&folder) else { continue };
            for entry in entries {
                let entry = entry?;
                seen += 1;
                if seen > MAX_ENTRIES {
                    return Err(io::Error::other("the folder has too many files to check for secrets"));
                }
                let kind = entry.file_type()?;
                if kind.is_dir() {
                    folders.push(entry.path());
                } else if kind.is_symlink() {
                    let Ok(target) = entry.path().canonicalize() else { continue };
                    let name = self.shown(&entry.path());
                    let inside = if target.is_dir() { format!("{name}/x") } else { name.clone() };
                    if classify(&inside) == PathClass::Secret {
                        found.push((target, name));
                    }
                }
            }
        }
        Ok(found)
    }

    /// Like [`Workspace::resolve`] for a file that may not exist yet; then `links` is 0.
    ///
    /// # Errors
    /// When the path is a link to nowhere, or leads through `..` after a missing folder.
    pub fn resolve_new(&self, path: &str) -> io::Result<Target> {
        let full = self.root.join(path);
        let mut existing = full.as_path();
        let mut missing = Vec::new();
        while fs::symlink_metadata(existing).is_err() {
            let (Some(Component::Normal(name)), Some(parent)) = (existing.components().next_back(), existing.parent())
            else {
                return Err(io::Error::other("this path cannot be created"));
            };
            missing.push(name);
            existing = parent;
        }
        if missing.is_empty() {
            return self.resolve(path);
        }
        let mut real = existing.canonicalize()?;
        real.extend(missing.iter().rev());
        self.target(path, real, 0)
    }

    /// Opens the file of a target once, and checks that it is still that file. Links put in place
    /// after the Guard's decision are refused.
    pub(crate) fn open_checked(&self, target: &Target) -> Result<File, String> {
        let changed = || "the file changed while Vatra was opening it".to_owned();
        let file = open_nofollow(&target.path).map_err(|_| changed())?;
        let same = self.unchanged(target) && same_file(&file, &target.path).map_err(|_| changed())?;
        if same { Ok(file) } else { Err(changed()) }
    }

    /// Relative with `/` inside the workspace, the full path outside.
    fn shown(&self, path: &Path) -> String {
        match path.strip_prefix(&self.root) {
            Ok(inside) => inside.iter().map(|part| part.to_string_lossy()).collect::<Vec<_>>().join("/"),
            Err(_) => path.to_string_lossy().into_owned(),
        }
    }

    /// Keeps the asked name too when links make it differ from the real one, so that the Guard sees both.
    fn target(&self, asked: &str, real: PathBuf, links: u64) -> io::Result<Target> {
        let root = if real.starts_with(&self.root) { Root::Workspace } else { Root::Outside };
        let shown = self.shown(&real);
        let mut asked = self.shown(&lexical(&self.root.join(asked)));
        let secret = |name: &str| classify(name) == PathClass::Secret;
        if !secret(&asked) && !secret(&shown) {
            for (target, link) in self.secret_targets()?.iter() {
                if let Ok(below) = real.strip_prefix(target) {
                    let below = below.to_string_lossy();
                    asked = if below.is_empty() { link.clone() } else { format!("{link}/{below}") };
                    break;
                }
            }
        }
        let asked = (asked != shown).then_some(asked);
        Ok(Target { root, path: real, shown, asked, links })
    }
}

/// Above this the check for secret links takes too long, and nothing unchecked is read.
const MAX_ENTRIES: usize = 500_000;

/// The path with `.` and `..` resolved by the text alone, without following links.
fn lexical(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => drop(out.pop()),
            other => out.push(other),
        }
    }
    out
}

/// Folders always have several links, so only files are counted.
#[cfg(unix)]
fn link_count(path: &Path) -> io::Result<u64> {
    use std::os::unix::fs::MetadataExt;
    let meta = path.metadata()?;
    Ok(if meta.is_file() { meta.nlink() } else { 1 })
}

#[cfg(not(unix))]
fn link_count(path: &Path) -> io::Result<u64> {
    path.metadata().map(|_| 1)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, reason = "a failed step must fail the test")]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn a_new_secret_link_counts_right_after_the_step_that_made_it() {
        let folder = tempfile::tempdir().unwrap();
        fs::write(folder.path().join("local"), "x").unwrap();
        let workspace = Workspace::open(folder.path()).unwrap();
        assert_eq!(workspace.resolve("local").unwrap().asked, None);
        std::os::unix::fs::symlink("local", folder.path().join(".env")).unwrap();
        workspace.files_changed();
        assert_eq!(workspace.resolve("local").unwrap().asked.as_deref(), Some(".env"));
    }
}
