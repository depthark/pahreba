//! Looks through the folders a command can see, before it starts, for what has to be hidden or
//! made read-only. Names are judged by `stayput_guard::classify`, the same rules the Guard uses.

use std::{
    collections::HashMap,
    fs,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
};

use stayput_contracts::PathClass;
use stayput_guard::{Refusal, classify};

/// Above this the check takes too long, and an unchecked command must not run.
const MAX_ENTRIES: usize = 500_000;

#[derive(Debug, Default, PartialEq)]
#[cfg_attr(target_os = "macos", allow(dead_code))]
pub(crate) struct Found {
    /// Files to hide: secrets, and files with a hard link from outside the workspace.
    pub(crate) hidden_files: Vec<PathBuf>,
    /// Folders to hide: secret folders and folders that could not be listed.
    pub(crate) hidden_dirs: Vec<PathBuf>,
    /// Every `.git`, folder or file.
    pub(crate) git: Vec<PathBuf>,
    /// Every `.stayput`.
    pub(crate) own: Vec<PathBuf>,
    seen: usize,
}

#[derive(Default)]
struct Linked {
    total: u64,
    paths: Vec<PathBuf>,
    secret: bool,
}

type Links = HashMap<(u64, u64), Linked>;

impl Found {
    /// `links`: also hide files that have another name outside `root`.
    pub(crate) fn scan(&mut self, root: &Path, links: bool) -> Result<(), Refusal> {
        let mut linked = Links::new();
        self.folder(root, root, &mut linked)?;
        if links {
            for file in linked.into_values() {
                if file.secret || file.total > file.paths.len() as u64 {
                    self.hidden_files.extend(file.paths);
                }
            }
        }
        self.hidden_files.sort();
        self.hidden_files.dedup();
        Ok(())
    }

    fn folder(&mut self, root: &Path, folder: &Path, linked: &mut Links) -> Result<(), Refusal> {
        let Ok(entries) = fs::read_dir(folder) else {
            // The command could give itself the right to list it, so it is hidden as a whole.
            self.hidden_dirs.push(folder.to_owned());
            return Ok(());
        };
        for entry in entries {
            let entry = entry.map_err(|error| unreadable(folder, &error))?;
            self.seen += 1;
            if self.seen > MAX_ENTRIES {
                return Err(Refusal::Setup("the folder has too many files to check for secrets".to_owned()));
            }
            self.entry(root, &entry.path(), linked)?;
        }
        Ok(())
    }

    fn entry(&mut self, root: &Path, path: &Path, linked: &mut Links) -> Result<(), Refusal> {
        let meta = path.symlink_metadata().map_err(|error| unreadable(path, &error))?;
        let shown = path.strip_prefix(root).unwrap_or(path).to_string_lossy();
        let name = path.file_name().unwrap_or_default();
        if name.eq_ignore_ascii_case(".git") {
            self.git.push(path.to_owned());
        } else if name.eq_ignore_ascii_case(".stayput") {
            self.own.push(path.to_owned());
        }
        if meta.is_symlink() {
            if classify(&shown) == PathClass::Secret {
                self.hide_target(root, path);
            }
        } else if meta.is_dir() {
            // A folder is hidden when everything in it counts as secret.
            if classify(&format!("{shown}/x")) == PathClass::Secret {
                self.hidden_dirs.push(path.to_owned());
            } else {
                self.folder(root, path, linked)?;
            }
        } else {
            let secret = classify(&shown) == PathClass::Secret;
            if meta.nlink() > 1 {
                let file = linked.entry((meta.dev(), meta.ino())).or_default();
                file.total = meta.nlink();
                file.secret |= secret;
                file.paths.push(path.to_owned());
            }
            if secret {
                self.hidden_files.push(path.to_owned());
            }
        }
        Ok(())
    }

    /// `.env -> config/prod.txt`: the content must not be readable under the other name either.
    fn hide_target(&mut self, root: &Path, link: &Path) {
        let Ok(target) = link.canonicalize() else { return };
        if !target.starts_with(root) {
            return;
        }
        if target.is_dir() {
            self.hidden_dirs.push(target);
        } else {
            self.hidden_files.push(target);
        }
    }
}

fn unreadable(path: &Path, error: &std::io::Error) -> Refusal {
    Refusal::Setup(format!("{} cannot be checked: {error}", path.display()))
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::symlink;

    use super::*;

    #[test]
    fn finds_secrets_links_and_git() {
        let base = tempfile::tempdir().unwrap();
        let root = base.path().join("w");
        for folder in ["a/.ssh", "a/.git", "conf"] {
            fs::create_dir_all(root.join(folder)).unwrap();
        }
        for file in ["a/.ssh/x", "a/.ENV", "a/ok.txt", "conf/prod.txt", "inner1", "outer"] {
            fs::write(root.join(file), "x").unwrap();
        }
        symlink("conf/prod.txt", root.join(".env")).unwrap();
        fs::hard_link(root.join("inner1"), root.join("inner2")).unwrap();
        fs::hard_link(root.join("outer"), base.path().join("elsewhere")).unwrap();
        let root = root.canonicalize().unwrap();
        let mut found = Found::default();
        found.scan(&root, true).unwrap();
        let shown = |paths: &[PathBuf]| {
            let mut all: Vec<_> =
                paths.iter().map(|path| path.strip_prefix(&root).unwrap().to_str().unwrap().to_owned()).collect();
            all.sort();
            all
        };
        assert_eq!(shown(&found.hidden_files), ["a/.ENV", "conf/prod.txt", "outer"]);
        assert_eq!(shown(&found.hidden_dirs), ["a/.ssh"]);
        assert_eq!(shown(&found.git), ["a/.git"]);
    }
}
