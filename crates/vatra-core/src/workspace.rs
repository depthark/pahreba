//! The one folder a task works in.

use std::{
    io,
    path::{Path, PathBuf},
};

use vatra_contracts::{Root, Target};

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
        Ok(match real.strip_prefix(&self.root) {
            Ok(inside) => {
                let parts: Vec<_> = inside.iter().map(|part| part.to_string_lossy()).collect();
                Target { root: Root::Workspace, shown: parts.join("/"), path: real, links }
            }
            Err(_) => Target { root: Root::Outside, shown: real.to_string_lossy().into_owned(), path: real, links },
        })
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
