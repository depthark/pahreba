//! The one folder a task works in.

use std::{
    fs::{self, File},
    io,
    path::{Component, Path, PathBuf},
};

use vatra_contracts::{Root, Target};

use crate::files::{open_nofollow, same_file};

#[derive(Clone, Debug)]
pub struct Workspace {
    root: PathBuf,
}

impl Workspace {
    /// # Errors
    /// When the folder does not exist or cannot be opened.
    pub fn open(root: &Path) -> io::Result<Self> {
        Ok(Self { root: root.canonicalize()? })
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
        Ok(self.target(real, links))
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
        Ok(self.target(real, 0))
    }

    /// Opens the file of a target once, and checks that it is still that file. Links put in place
    /// after the Guard's decision are refused.
    pub(crate) fn open_checked(&self, target: &Target) -> Result<File, String> {
        let changed = || "the file changed while Vatra was opening it".to_owned();
        let file = open_nofollow(&target.path).map_err(|_| changed())?;
        let now = self.resolve(&target.path.to_string_lossy()).map_err(|_| changed())?;
        let same = now == *target && same_file(&file, &target.path).map_err(|_| changed())?;
        if same { Ok(file) } else { Err(changed()) }
    }

    fn target(&self, real: PathBuf, links: u64) -> Target {
        match real.strip_prefix(&self.root) {
            Ok(inside) => {
                let parts: Vec<_> = inside.iter().map(|part| part.to_string_lossy()).collect();
                Target { root: Root::Workspace, shown: parts.join("/"), path: real, links }
            }
            Err(_) => Target { root: Root::Outside, shown: real.to_string_lossy().into_owned(), path: real, links },
        }
    }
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
