//! The workspace before and after a command: what changed, what must be put back at once, and what
//! `vatra undo` can take back (decisions 0005 and 0008).

use std::{
    collections::{BTreeMap, BTreeSet},
    ffi::OsString,
    fs, io,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

use ignore::gitignore::{Gitignore, GitignoreBuilder};
use serde::{Deserialize, Serialize};
use vatra_contracts::{Hash, PathClass};
use vatra_guard::{StopFlag, classify};

use crate::{
    blobs::Blobs,
    files::{clear_locks, hash, hash_while, mode_of, open_nofollow, set_mode, write_new},
};

#[derive(Clone, Copy)]
pub(crate) struct Caps {
    pub files: usize,
    pub bytes: u64,
}

pub(crate) const CAPS: Caps = Caps { files: 20_000, bytes: 500 * 1024 * 1024 };

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum Kind {
    Folder {
        mode: u32,
    },
    /// `hash` is `None` when the content was not saved.
    File {
        mode: u32,
        hash: Option<Hash>,
    },
    Link {
        #[serde(with = "link_target")]
        to: PathBuf,
    },
    /// Pipes, sockets and anything behind a link.
    Other,
}

/// A link may point to a name that is not Unicode, which JSON text cannot hold.
mod link_target {
    use std::path::{Path, PathBuf};

    use serde::{Deserialize, Deserializer, Serialize as _, Serializer};

    pub fn serialize<S: Serializer>(to: &Path, serializer: S) -> Result<S::Ok, S::Error> {
        match to.to_str() {
            Some(text) => text.serialize(serializer),
            None => to.as_os_str().as_encoded_bytes().serialize(serializer),
        }
    }

    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Stored {
        Text(String),
        #[cfg_attr(not(unix), allow(dead_code, reason = "such a link is refused there"))]
        Bytes(Vec<u8>),
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<PathBuf, D::Error> {
        match Stored::deserialize(deserializer)? {
            Stored::Text(text) => Ok(text.into()),
            #[cfg(unix)]
            Stored::Bytes(bytes) => Ok(<std::ffi::OsString as std::os::unix::ffi::OsStringExt>::from_vec(bytes).into()),
            #[cfg(not(unix))]
            Stored::Bytes(_) => Err(serde::de::Error::custom("a link target that is not Unicode")),
        }
    }
}

/// Cheap proof that a file was not written to. The change time cannot be set back by a program.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Stamp {
    size: u64,
    inode: u64,
    modified_ns: i128,
    changed_ns: i128,
}

/// Older than this, a change time cannot be the one a later write would get.
const SETTLED_NS: i128 = 2_000_000_000;

impl Stamp {
    /// May an equal stamp, seen at `taken_ns`, stand for equal content later? Any write after
    /// that moment sets the change time to the time of the write, and no program can set it to a
    /// chosen value. So it differs from a change time that was already old then. A file system
    /// that counts time in steps of 10 ms or more (HFS+, exFAT) is never trusted: there the change
    /// time is too coarse, or not one at all.
    fn settled(&self, taken_ns: i128) -> bool {
        self.changed_ns % 10_000_000 != 0 && taken_ns - self.changed_ns >= SETTLED_NS
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct Node {
    pub(crate) kind: Kind,
    pub(crate) stamp: Option<Stamp>,
    pub(crate) size: u64,
    pub(crate) ignored: bool,
}

/// Paths are relative, with `/`. A folder sorts before what is in it.
#[derive(Debug, Default, Serialize, Deserialize)]
pub(crate) struct Tree {
    pub(crate) nodes: BTreeMap<String, Node>,
    /// The ignore files as they were before the command: folder and content.
    pub(crate) rules: Vec<(String, String)>,
    /// When the walk began, by this computer's clock. Kept beside the tree, not in it, so that equal
    /// trees are stored once.
    #[serde(skip)]
    pub(crate) taken_ns: i128,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct Change {
    pub path: String,
    pub before: Option<Kind>,
    pub after: Option<Kind>,
    pub ignored: bool,
}

/// What one effect changed. The data of `vatra undo`.
#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct ChangeSet {
    pub intent_seq: u64,
    pub workspace: PathBuf,
    pub changes: Vec<Change>,
    /// Git folders that changed, with a digest of their whole content afterwards.
    pub units: Vec<(String, Hash)>,
    /// Compared after an interruption: the user may have made some of these changes.
    pub unsure: bool,
    /// `after` is what Vatra itself wrote, so nothing of the person's can be in it. Not so for a
    /// command, during which the person may have worked.
    #[serde(default)]
    pub exact: bool,
}

#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct Snapshot {
    pub intent_seq: u64,
    pub workspace: PathBuf,
    pub tree: Tree,
}

fn is_git(name: &str) -> bool {
    name.eq_ignore_ascii_case(".git")
}

fn under(path: &str, folder: &str) -> bool {
    path.strip_prefix(folder).is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

/// Something the walk could not look at: a name that is not UTF-8, a path that is too long, a
/// folder that stays closed.
struct Broken {
    full: PathBuf,
    shown: String,
}

struct Walk<'a> {
    root: &'a Path,
    /// Vatra's data folder, in case it is inside the workspace.
    skip: Option<&'a Path>,
    /// Read ignore files from disk, or use the ones given at the start.
    collect: bool,
    /// Take back the rights a command took away. Without it the walk changes nothing.
    repair: bool,
    matchers: Vec<(String, Gitignore)>,
    tree: Tree,
    broken: Vec<Broken>,
}

impl Walk<'_> {
    fn add_rules(&mut self, folder: &str, text: &str) {
        let mut builder = GitignoreBuilder::new(self.root.join(folder));
        for line in text.lines() {
            // A broken line is skipped, as git does.
            let _ = builder.add_line(None, line);
        }
        if let Ok(matcher) = builder.build() {
            self.matchers.push((folder.to_owned(), matcher));
        }
    }

    fn read_rules(&mut self, folder: &str, name: &str) {
        let path = self.root.join(folder).join(name);
        let text = open_nofollow(&path).ok().and_then(|file| io::read_to_string(file).ok());
        if let Some(text) = text {
            self.add_rules(folder, &text);
            self.tree.rules.push((folder.to_owned(), text));
        }
    }

    fn is_ignored(&self, path: &str, is_folder: bool) -> bool {
        let full = self.root.join(path);
        self.matchers
            .iter()
            .rev()
            .filter(|(folder, _)| folder.is_empty() || under(path, folder))
            .map(|(_, matcher)| matcher.matched(&full, is_folder))
            .find(|found| !found.is_none())
            .is_some_and(|found| found.is_ignore())
    }

    fn folder(&mut self, folder: &str, ignored: bool) {
        if self.collect {
            if folder.is_empty() {
                self.read_rules("", ".git/info/exclude");
            }
            self.read_rules(folder, ".gitignore");
        }
        let full = self.root.join(folder);
        let names = match self.names(&full) {
            Ok(names) => names,
            Err(_) => return self.broken.push(Broken { full, shown: folder.to_owned() }),
        };
        for name in names {
            let Some(name) = name.to_str() else {
                let shown = Path::new(folder).join(&name).to_string_lossy().into_owned();
                self.broken.push(Broken { full: full.join(&name), shown });
                continue;
            };
            let path = if folder.is_empty() { name.to_owned() } else { format!("{folder}/{name}") };
            let full = self.root.join(&path);
            if self.skip == Some(full.as_path()) {
                continue;
            }
            let meta = fs::symlink_metadata(&full);
            // Git's own files are never "ignored", whatever a pattern says.
            let node = meta.and_then(|meta| {
                let ignored = ignored || (!is_git(name) && !under_git(folder) && self.is_ignored(&path, meta.is_dir()));
                node_of(&full, &meta, ignored)
            });
            let Ok(node) = node else {
                self.broken.push(Broken { full, shown: path });
                continue;
            };
            let (is_folder, ignored) = (matches!(node.kind, Kind::Folder { .. }), node.ignored);
            self.tree.nodes.insert(path.clone(), node);
            if is_folder {
                self.folder(&path, ignored);
            }
        }
    }

    /// The names in a folder, sorted.
    fn names(&self, full: &Path) -> io::Result<Vec<OsString>> {
        let list = || -> io::Result<Vec<OsString>> {
            let mut names = Vec::new();
            for entry in fs::read_dir(full)? {
                names.push(entry?.file_name());
            }
            names.sort();
            // A folder can be listed and still keep what is in it closed.
            if let Some(first) = names.first() {
                match fs::symlink_metadata(full.join(first)) {
                    Err(error) if error.kind() == io::ErrorKind::PermissionDenied => return Err(error),
                    _ => {}
                }
            }
            Ok(names)
        };
        match list() {
            // A command may have taken the right to look inside. The folder is the user's own.
            Err(error) if self.repair && error.kind() == io::ErrorKind::PermissionDenied => {
                unlock(full);
                list()
            }
            other => other,
        }
    }
}

fn under_git(folder: &str) -> bool {
    folder.split('/').any(is_git)
}

fn node_of(full: &Path, meta: &fs::Metadata, ignored: bool) -> io::Result<Node> {
    let kind = if meta.is_dir() {
        Kind::Folder { mode: mode_of(meta) }
    } else if meta.is_file() {
        Kind::File { mode: mode_of(meta), hash: None }
    } else if meta.is_symlink() {
        Kind::Link { to: fs::read_link(full)? }
    } else {
        Kind::Other
    };
    Ok(Node { kind, stamp: stamp(meta), size: if meta.is_file() { meta.len() } else { 0 }, ignored })
}

#[cfg(unix)]
fn stamp(meta: &fs::Metadata) -> Option<Stamp> {
    use std::os::unix::fs::MetadataExt as _;
    let ns = |seconds: i64, nanos: i64| i128::from(seconds) * 1_000_000_000 + i128::from(nanos);
    Some(Stamp {
        size: meta.size(),
        inode: meta.ino(),
        modified_ns: ns(meta.mtime(), meta.mtime_nsec()),
        changed_ns: ns(meta.ctime(), meta.ctime_nsec()),
    })
}

/// Without a change time the content has to be compared.
#[cfg(not(unix))]
fn stamp(_meta: &fs::Metadata) -> Option<Stamp> {
    None
}

struct Walked {
    tree: Tree,
    broken: Vec<Broken>,
}

fn walk(root: &Path, skip: Option<&Path>, rules: Option<&[(String, String)]>, repair: bool) -> Walked {
    let collect = rules.is_none();
    let (matchers, tree, broken) = (Vec::new(), Tree::default(), Vec::new());
    let mut walk = Walk { root, skip, collect, repair, matchers, tree, broken };
    for (folder, text) in rules.unwrap_or_default() {
        walk.add_rules(folder, text);
    }
    walk.folder("", false);
    Walked { tree: walk.tree, broken: walk.broken }
}

/// All of it, or an error: nothing may run when a part cannot be saved.
fn walk_all(root: &Path, skip: Option<&Path>) -> io::Result<Tree> {
    let walked = walk(root, skip, None, true);
    match walked.broken.first() {
        None => Ok(walked.tree),
        Some(broken) => Err(io::Error::other(format!("{} cannot be read", broken.shown))),
    }
}

/// Is the part that is not ignored small enough to be saved?
pub(crate) fn fits(root: &Path, caps: Caps) -> bool {
    let Ok(tree) = walk_all(root, None) else { return false };
    let (mut files, mut bytes) = (0, 0);
    for (path, node) in &tree.nodes {
        // Git objects are saved too, but commands cannot write them and a repository holds many:
        // they do not decide whether a command can be undone.
        if node.ignored || !matches!(node.kind, Kind::File { .. }) || is_git_object(path) {
            continue;
        }
        files += 1;
        bytes += node.size;
    }
    files <= caps.files && bytes <= caps.bytes
}

/// The parts of a repository without a `.git` folder of its own.
const BARE_PARTS: &[&str] = &[
    "head",
    "config",
    "config.worktree",
    "commondir",
    "gitdir",
    "hooks",
    "info",
    "modules",
    "worktrees",
    "objects",
    "refs",
    "packed-refs",
];

/// Folders among the changes that git would now take for a repository, whatever their name is.
fn bare_repositories(root: &Path, changes: &[Change]) -> BTreeSet<String> {
    let mut seen = BTreeSet::new();
    let mut found = BTreeSet::new();
    for change in changes.iter().filter(|change| change.after.is_some()) {
        let mut folder = change.path.as_str();
        while !folder.is_empty() {
            folder = folder.rsplit_once('/').map_or("", |(parent, _)| parent);
            if !seen.insert(folder.to_owned()) {
                break;
            }
            let full = root.join(folder);
            let has = |name: &str| full.join(name).symlink_metadata().is_ok();
            if !under_git(folder) && has("HEAD") && (has("objects") || has("commondir")) {
                found.insert(folder.to_owned());
            }
        }
    }
    found
}

fn is_bare_part(path: &str, repositories: &BTreeSet<String>) -> bool {
    repositories.iter().any(|folder| {
        let inside =
            if folder.is_empty() { Some(path) } else { path.strip_prefix(folder).and_then(|p| p.strip_prefix('/')) };
        let first = inside.and_then(|inside| inside.split('/').next()).unwrap_or_default();
        BARE_PARTS.contains(&first.to_lowercase().as_str())
    })
}

/// What ordinary git work writes in a git folder: a commit, a fetch, a merge, a rebase. A lock file
/// of one of these counts too. This is an allow list: a name that is not here is treated as strictly
/// as `config` and `hooks`, which can make git run a program.
const GIT_WORK_FILES: &[&str] = &[
    "HEAD",
    "ORIG_HEAD",
    "FETCH_HEAD",
    "MERGE_HEAD",
    "CHERRY_PICK_HEAD",
    "REVERT_HEAD",
    "REBASE_HEAD",
    "BISECT_HEAD",
    "AUTO_MERGE",
    "COMMIT_EDITMSG",
    "MERGE_MSG",
    "MERGE_MODE",
    "SQUASH_MSG",
    "TAG_EDITMSG",
    "index",
    "packed-refs",
];

/// Folders that hold ordinary git work. They stay where they are themselves.
const GIT_WORK_FOLDERS: &[&str] = &["refs", "logs", "objects"];

/// Is this what git writes when the person works? The sandbox keeps commands out of `.git`, so such
/// a change during a command is the person's and is left alone (decision 0005). The new thing must
/// be a plain file with one name, not executable, or a real folder.
fn is_git_work(root: &Path, before: &Tree, now: &Tree, change: &Change) -> bool {
    let parts: Vec<&str> = change.path.split('/').collect();
    let Some(at) = parts.iter().position(|part| is_git(part)) else { return false };
    let mut inside = at + 1;
    // The git folder of a worktree or a submodule, when it is one and was one before.
    if let Some(["worktrees" | "modules", _, _, ..]) = parts.get(inside..) {
        let head = format!("{}/HEAD", parts.get(..inside + 2).unwrap_or_default().join("/"));
        if !before.nodes.get(&head).is_some_and(|node| matches!(node.kind, Kind::File { .. })) {
            return false;
        }
        inside += 2;
    }
    let inner = parts.get(inside..).unwrap_or_default();
    let top_folder = matches!(inner, [name] if GIT_WORK_FOLDERS.contains(name));
    let known = match inner {
        [file] => top_folder || GIT_WORK_FILES.contains(&file.strip_suffix(".lock").unwrap_or(file)),
        ["refs" | "logs", ..] => true,
        ["objects", folder, rest @ ..] => {
            let hashed = folder.len() == 2 && folder.bytes().all(|byte| byte.is_ascii_hexdigit());
            (hashed || *folder == "pack") && rest.len() <= 1
        }
        _ => false,
    };
    if !known {
        return false;
    }
    let is_folder = |node: &Node| matches!(node.kind, Kind::Folder { .. });
    match &change.after {
        Some(Kind::Folder { .. }) => true,
        Some(Kind::File { mode, .. }) => {
            !top_folder && !executable(*mode) && links(&root.join(&change.path)).is_ok_and(|links| links == 1)
        }
        // Something was taken out. Not when a folder on the way became something else, or one of
        // the main folders is gone: then what was in it has to come back.
        None => {
            let replaced = (at + 1..parts.len()).any(|end| {
                let above = parts.get(..end).unwrap_or_default().join("/");
                now.nodes.get(&above).is_some_and(|node| !is_folder(node))
            });
            let main = parts.get(..=inside).unwrap_or_default().join("/");
            !top_folder && !replaced && (inner.len() == 1 || now.nodes.get(&main).is_some_and(is_folder))
        }
        _ => false,
    }
}

/// Elsewhere the mode only says read-only.
fn executable(mode: u32) -> bool {
    cfg!(unix) && mode & 0o111 != 0
}

/// How many names the file has.
#[cfg(unix)]
fn links(path: &Path) -> io::Result<u64> {
    use std::os::unix::fs::MetadataExt as _;
    fs::symlink_metadata(path).map(|meta| meta.nlink())
}

/// std has no stable count here.
#[cfg(not(unix))]
fn links(path: &Path) -> io::Result<u64> {
    fs::symlink_metadata(path).map(|_| 1)
}

/// Git folders that are another folder now than before the command.
fn replaced_git_folders(before: &Tree, now: &Tree) -> Vec<String> {
    let inode = |node: &Node| node.stamp.map(|stamp| stamp.inode);
    before
        .nodes
        .iter()
        .filter(|(path, _)| path.rsplit('/').next().is_some_and(is_git))
        .filter(|(path, old)| now.nodes.get(*path).is_some_and(|new| inode(new) != inode(old)))
        .map(|(path, _)| path.clone())
        .collect()
}

/// Is this a path a command must never change?
fn protected(path: &str, linked: &BTreeSet<String>) -> bool {
    matches!(classify(path), PathClass::Control | PathClass::StartsByItself)
        || linked.iter().any(|target| under(path, target))
}

/// Where protected links point to inside the workspace: changing the target changes the file.
fn linked(tree: &Tree) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for (path, node) in &tree.nodes {
        let Kind::Link { to } = &node.kind else { continue };
        if !protected(path, &BTreeSet::new()) || to.is_absolute() {
            continue;
        }
        let mut parts: Vec<&str> = path.split('/').collect();
        parts.pop();
        for part in to.to_str().unwrap_or_default().split('/') {
            match part {
                "" | "." => {}
                ".." => drop(parts.pop()),
                other => parts.push(other),
            }
        }
        out.insert(parts.join("/"));
    }
    out
}

/// Git objects can be many and large, and their names are the hashes of their content: they start
/// nothing. The sandbox keeps commands from writing there; here only the change time is compared.
fn is_git_object(path: &str) -> bool {
    let parts: Vec<&str> = path.split('/').collect();
    let at = parts.iter().position(|part| is_git(part));
    at.and_then(|at| parts.get(at + 1..=at + 2)).is_some_and(|next| next[0] == "objects" && next[1] != "info")
}

/// Saves the workspace before a command. When the command cannot be undone, only the paths it must
/// not change are saved. A file with the same settled stamp as in `known` keeps the hash of then.
pub(crate) fn take(
    root: &Path,
    skip: Option<&Path>,
    blobs: &mut Blobs,
    undoable: bool,
    known: Option<&Tree>,
) -> io::Result<Tree> {
    let taken_ns = now_ns();
    let mut tree = walk_all(root, skip)?;
    tree.taken_ns = taken_ns;
    let linked = linked(&tree);
    let mut unsaved = Vec::new();
    for (path, node) in &mut tree.nodes {
        if let Kind::File { hash, .. } = &mut node.kind {
            let protected = protected(path, &linked) && !(is_git_object(path) && node.stamp.is_some());
            if protected || (undoable && !node.ignored) {
                *hash = reused(known, path, node.stamp).filter(|hash| blobs.has(hash));
                if hash.is_none() {
                    unsaved.push(path.clone());
                }
            }
        }
    }
    let sources: Vec<PathBuf> = unsaved.iter().map(|path| root.join(path)).collect();
    for (path, saved) in unsaved.iter().zip(blobs.save_all(&sources)?) {
        if let Some(Node { kind: Kind::File { hash, .. }, .. }) = tree.nodes.get_mut(path) {
            *hash = Some(saved);
        }
    }
    Ok(tree)
}

fn now_ns() -> i128 {
    // Before 1970 nothing is settled, so everything is read again.
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |since| since.as_nanos() as i128)
}

/// The hash of an earlier tree, when the file cannot have been written to since.
fn reused(known: Option<&Tree>, path: &str, stamp: Option<Stamp>) -> Option<Hash> {
    let known = known?;
    let old = known.nodes.get(path)?;
    let Kind::File { hash, .. } = &old.kind else { return None };
    let same = old.stamp == stamp && stamp.is_some_and(|stamp| stamp.settled(known.taken_ns));
    hash.filter(|_| same)
}

/// Takes away what a command can put in the way of Vatra: flags, access lists and missing rights
/// of the owner.
fn unlock(path: &Path) {
    let Ok(meta) = fs::symlink_metadata(path) else { return };
    clear_locks(path);
    if !meta.is_symlink() {
        let rights = if meta.is_dir() { 0o700 } else { 0o600 };
        // What still fails is seen by the next step.
        let _ = set_mode(path, mode_of(&meta) | rights);
    }
}

/// Does `act` on `path`. When it fails, unlocks the path and its folder and tries once more. The
/// folder gets its rights back.
fn insist<T>(path: &Path, mut act: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    let first = act();
    if first.is_ok() {
        return first;
    }
    let parent = path.parent();
    let mode = parent.and_then(|parent| fs::symlink_metadata(parent).ok()).map(|meta| mode_of(&meta));
    if let Some(parent) = parent {
        unlock(parent);
    }
    unlock(path);
    let second = act();
    if let (Some(parent), Some(mode)) = (parent, mode) {
        let _ = set_mode(parent, mode);
    }
    second
}

/// What may have changed, without reading any file: the new content has no hash yet.
fn compare(before: &Tree, now: &Tree) -> Vec<Change> {
    let paths: BTreeSet<&String> = before.nodes.keys().chain(now.nodes.keys()).collect();
    let mut changes = Vec::new();
    for path in paths {
        let (old, new) = (before.nodes.get(path), now.nodes.get(path));
        let ignored = old.or(new).is_some_and(|node| node.ignored);
        if let (Some(old), Some(new)) = (old, new)
            && (unchanged(old, new, before.taken_ns) || same_object(path, old, new))
        {
            continue;
        }
        let before = old.map(|node| node.kind.clone());
        let after = new.map(|node| node.kind.clone());
        changes.push(Change { path: path.clone(), before, after, ignored });
    }
    changes
}

/// A file with the same stamp is not read again, unless it was saved and its stamp was so fresh
/// that a later write could have the same one.
fn unchanged(old: &Node, new: &Node, taken_ns: i128) -> bool {
    let (Kind::File { hash, .. }, Kind::File { .. }) = (&old.kind, &new.kind) else { return false };
    old.stamp == new.stamp && old.stamp.is_some_and(|stamp| hash.is_none() || stamp.settled(taken_ns))
}

/// A git object that was not saved cannot be compared. Git gives old objects new time stamps by
/// itself, so the same file of the same size counts as unchanged.
fn same_object(path: &str, old: &Node, new: &Node) -> bool {
    let (Some(then), Some(now)) = (old.stamp, new.stamp) else { return false };
    let unsaved = matches!(old.kind, Kind::File { hash: None, .. });
    unsaved && is_git_object(path) && old.kind == new.kind && then.size == now.size && then.inode == now.inode
}

/// Can only the content tell whether this changed? Not for a new file or one of another size: those
/// are changed, and reading one could take for ever, because a command can make a file of any size.
fn needs_reading(change: &Change, before: &Tree, now: &Tree) -> bool {
    let size = |tree: &Tree| tree.nodes.get(&change.path).map(|node| node.size);
    matches!(
        (&change.before, &change.after),
        (Some(Kind::File { mode: old, hash: Some(_) }), Some(Kind::File { mode: new, .. })) if old == new
    ) && size(before) == size(now)
}

/// Reads the new content of one change, at most `most` bytes.
fn read_new(root: &Path, change: &mut Change, most: u64, repair: bool, stop: &StopFlag) {
    if change.ignored {
        return;
    }
    if let Some(Kind::File { hash, .. }) = &mut change.after {
        let full = root.join(&change.path);
        // A file that cannot be read counts as changed.
        let read = || hash_while(&full, most, stop);
        *hash = match read() {
            Err(error) if repair && error.kind() == io::ErrorKind::PermissionDenied => {
                unlock(&full);
                read().ok()
            }
            other => other.ok(),
        };
    }
}

fn differs(change: &Change) -> bool {
    match (&change.before, &change.after) {
        // A file whose content was not saved cannot be proven unchanged.
        (Some(Kind::File { hash: None, .. }), _) => true,
        (before, after) => before != after,
    }
}

/// Splits into what is changed for certain, without reading anything, and what has to be read.
fn known_first(changes: Vec<Change>, before: &Tree, now: &Tree) -> (Vec<Change>, Vec<Change>) {
    let (open, mut known): (Vec<Change>, Vec<Change>) =
        changes.into_iter().partition(|change| needs_reading(change, before, now));
    known.retain(differs);
    (known, open)
}

/// Reads the changes of [`needs_reading`], each no further than its saved size, and drops what
/// turns out to be the same.
fn measure_open(root: &Path, mut changes: Vec<Change>, now: &Tree, repair: bool) -> Vec<Change> {
    for change in &mut changes {
        let most = now.nodes.get(&change.path).map_or(0, |node| node.size);
        read_new(root, change, most, repair, &StopFlag::default());
    }
    changes.retain(differs);
    changes
}

/// Reads all new content and drops what turns out to be the same. After a stop nothing more is
/// read, and what was not read counts as changed.
fn measure(root: &Path, mut changes: Vec<Change>, repair: bool, stop: &StopFlag) -> Vec<Change> {
    for change in &mut changes {
        read_new(root, change, u64::MAX, repair, stop);
    }
    changes.retain(differs);
    changes
}

/// Moves something out of the way without losing it. Returns where it is now.
fn move_aside(from: &Path, keep: Option<&Path>) -> io::Result<Option<PathBuf>> {
    insist(from, || move_once(from, keep))
}

/// `wanted`, or `wanted.1` and so on when it is taken.
pub(crate) fn free_name(wanted: &Path) -> PathBuf {
    let mut free = wanted.to_path_buf();
    let mut number = 1;
    while fs::symlink_metadata(&free).is_ok() {
        free = PathBuf::from(format!("{}.{number}", wanted.display()));
        number += 1;
    }
    free
}

fn move_once(from: &Path, keep: Option<&Path>) -> io::Result<Option<PathBuf>> {
    let meta = fs::symlink_metadata(from)?;
    let mut kept = None;
    if let Some(keep) = keep {
        if let Some(parent) = keep.parent() {
            fs::create_dir_all(parent)?;
        }
        let free = free_name(keep);
        // Renaming fails across file systems; then it is copied.
        if fs::rename(from, &free).is_ok() {
            return Ok(Some(free));
        }
        if let Err(error) = copy_tree(from, &free) {
            // Half a copy only takes room. The original stays.
            let _ = if meta.is_dir() { fs::remove_dir_all(&free) } else { fs::remove_file(&free) };
            return Err(error);
        }
        kept = Some(free);
    }
    if meta.is_dir() { fs::remove_dir_all(from) } else { fs::remove_file(from) }?;
    Ok(kept)
}

fn copy_tree(from: &Path, to: &Path) -> io::Result<()> {
    let meta = fs::symlink_metadata(from)?;
    if meta.is_dir() {
        fs::create_dir(to)?;
        for entry in fs::read_dir(from)? {
            let name = entry?.file_name();
            copy_tree(&from.join(&name), &to.join(&name))?;
        }
    } else if meta.is_symlink() {
        make_link(&fs::read_link(from)?, to)?;
    } else if meta.is_file() {
        fs::copy(from, to)?;
    } else {
        return Err(io::Error::other("this kind of file cannot be copied"));
    }
    Ok(())
}

/// Moves what cannot be looked at into quarantine. When it cannot be named (a path that is too
/// long) the nearest folder that can be moved goes with it, the whole new tree if there is one.
/// Returns the path that was moved.
fn move_unreadable(root: &Path, before: &Tree, broken: &Broken, quarantine: Option<&Path>) -> Option<String> {
    let above = broken.full.ancestors().take_while(|path| *path != root);
    let inside = |path: &Path| path.strip_prefix(root).unwrap_or(path).to_path_buf();
    let new = |path: &&Path| !before.nodes.contains_key(&*inside(path).to_string_lossy());
    let topmost_new = above.clone().skip(1).take_while(new).last();
    let own = fs::symlink_metadata(&broken.full).is_ok();
    // The entry itself when it can be named, otherwise the folders around it.
    let candidates = own.then_some(broken.full.as_path()).into_iter().chain(topmost_new).chain(above.skip(1));
    for (number, from) in candidates.enumerate() {
        let shown = inside(from);
        let keep = quarantine.map(|folder| folder.join(&shown));
        let short = quarantine.map(|folder| folder.join(format!("unreadable-{number}")));
        if move_aside(from, keep.as_deref()).is_ok() || move_aside(from, short.as_deref()).is_ok() {
            return Some(shown.to_string_lossy().into_owned());
        }
    }
    None
}

/// The first part of `path` above the last one that exists but is not a real folder.
fn blocked_parent(root: &Path, path: &str) -> Option<PathBuf> {
    let parts: Vec<&str> = path.split('/').collect();
    let mut full = root.to_path_buf();
    for part in parts.iter().take(parts.len().saturating_sub(1)) {
        full.push(part);
        match fs::symlink_metadata(&full) {
            Ok(meta) if meta.is_dir() => {}
            Ok(_) => return Some(full),
            Err(_) => return None,
        }
    }
    None
}

#[cfg(unix)]
fn make_link(to: &Path, at: &Path) -> io::Result<()> {
    std::os::unix::fs::symlink(to, at)
}

#[cfg(windows)]
fn make_link(to: &Path, at: &Path) -> io::Result<()> {
    std::os::windows::fs::symlink_file(to, at)
}

/// Puts one entry back. The path must be free, or hold the same kind of thing.
fn put_back(root: &Path, path: &str, kind: &Kind, blobs: &Blobs) -> io::Result<()> {
    if blocked_parent(root, path).is_some() {
        return Err(io::Error::other("a folder on the way was replaced"));
    }
    let full = root.join(path);
    insist(&full, || put_once(&full, kind, blobs))
}

fn put_once(full: &Path, kind: &Kind, blobs: &Blobs) -> io::Result<()> {
    if let Some(parent) = full.parent() {
        fs::create_dir_all(parent)?;
    }
    match kind {
        Kind::Folder { mode } => {
            if fs::symlink_metadata(full).is_err() {
                fs::create_dir(full)?;
            }
            set_mode(full, *mode)
        }
        Kind::File { mode, hash: Some(saved) } => {
            let content = blobs.load(saved)?;
            let temporary = full.with_file_name(format!(".vatra-restore-{}.tmp", std::process::id()));
            let _ = fs::remove_file(&temporary);
            let written = write_new(&temporary, &content, *mode).or_else(|error| {
                // A clone needs no room for the content, so it can work on a full disk.
                let _ = fs::remove_file(&temporary);
                blobs.clone_to(saved, &temporary).map_err(|_| error)?;
                set_mode(&temporary, *mode)
            });
            let moved = written.and_then(|()| fs::rename(&temporary, full));
            if moved.is_err() {
                let _ = fs::remove_file(&temporary);
            }
            moved
        }
        Kind::Link { to } => make_link(to, full),
        Kind::File { hash: None, .. } | Kind::Other => Err(io::Error::other("the content was not saved")),
    }
}

fn same_type(change: &Change) -> bool {
    match (&change.before, &change.after) {
        (Some(before), Some(after)) => std::mem::discriminant(before) == std::mem::discriminant(after),
        _ => false,
    }
}

/// What a command was not allowed to change and what was done about it.
#[derive(Debug, Default)]
pub(crate) struct Forbidden {
    pub reverted: Vec<String>,
    /// Still as the command left them.
    pub stuck: Vec<String>,
}

/// The changes a command must not make, and the others. Ordinary git work is in neither.
fn sort_out(root: &Path, before: &Tree, now: &Tree, changes: Vec<Change>) -> (Vec<Change>, Vec<Change>) {
    let linked = linked(before);
    let bare = bare_repositories(root, &changes);
    // A git folder that appeared, vanished or was replaced is put back as one piece.
    let units: Vec<String> = changes
        .iter()
        .filter(|c| !same_type(c) && c.path.rsplit('/').next().is_some_and(is_git))
        .map(|c| c.path.clone())
        .collect();
    let replaced = replaced_git_folders(before, now);
    let strict = |path: &str| units.iter().chain(&replaced).chain(&linked).any(|whole| under(path, whole));
    changes.into_iter().filter(|c| strict(&c.path) || !is_git_work(root, before, now, c)).partition(|c| {
        protected(&c.path, &linked) || is_bare_part(&c.path, &bare) || units.iter().any(|unit| under(&c.path, unit))
    })
}

/// When the quarantine cannot be written, as on a full disk, the thing stays where it is under a
/// name that nothing starts, without the right to run. Returns that name.
fn disarm(from: &Path) -> io::Result<PathBuf> {
    let free = free_name(&PathBuf::from(format!("{}.vatra-kept", from.display())));
    insist(from, || fs::rename(from, &free))?;
    let meta = fs::symlink_metadata(&free)?;
    if meta.is_file() {
        set_mode(&free, mode_of(&meta) & !0o111)?;
    }
    Ok(free)
}

/// Where a forbidden thing went.
enum Taken {
    /// Out of the workspace; the path of the copy, if one was made.
    Kept(Option<PathBuf>),
    /// Beside its old place, under a harmless name.
    Aside(PathBuf),
    /// Removed or emptied, and why it could not be kept.
    Lost(io::ErrorKind),
}

/// Takes away what can be neither moved nor renamed, as on a full disk: a file or a link is removed,
/// or else cut to nothing. A folder goes only when it is empty, so that nothing in it is lost unsaid.
fn destroy(path: &Path) -> io::Result<()> {
    let meta = fs::symlink_metadata(path)?;
    if meta.is_dir() {
        return insist(path, || fs::remove_dir(path));
    }
    insist(path, || fs::remove_file(path)).or_else(|error| if meta.is_file() { cut(path) } else { Err(error) })
}

/// Empties a file. Not one with a second name, whose content is still wanted there.
fn cut(path: &Path) -> io::Result<()> {
    insist(path, || {
        if links(path)? != 1 || !fs::symlink_metadata(path)?.is_file() {
            return Err(io::Error::other("this file cannot be emptied"));
        }
        fs::OpenOptions::new().write(true).open(path)?.set_len(0)?;
        set_mode(path, mode_of(&fs::symlink_metadata(path)?) & !0o111)
    })
}

/// Gets a forbidden thing out of the way: into quarantine, or else under a harmless name, or else it
/// is destroyed.
fn take_away(root: &Path, path: &str, keep: Option<&Path>) -> io::Result<Taken> {
    let from = root.join(path);
    let error = match move_aside(&from, keep) {
        Ok(kept) => return Ok(Taken::Kept(kept)),
        Err(error) => error,
    };
    if let Ok(to) = disarm(&from) {
        return Ok(Taken::Aside(to));
    }
    match destroy(&from) {
        Ok(()) => Ok(Taken::Lost(error.kind())),
        Err(_) => Err(error),
    }
}

fn no_room(kind: io::ErrorKind) -> bool {
    matches!(kind, io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded)
}

/// What the notice adds to the name of a thing that was not kept.
fn lost(kind: io::ErrorKind) -> String {
    let why = if no_room(kind) { "the disk is full" } else { "it could not be moved" };
    format!(" (not kept, {why})")
}

/// Where the forbidden things went.
#[derive(Default)]
struct Moved {
    /// What the notice adds to a name.
    said: BTreeMap<String, String>,
    /// The copies that can still be given up for the person's own version.
    copies: BTreeMap<String, PathBuf>,
}

impl Moved {
    fn note(&mut self, root: &Path, path: &str, taken: Taken) {
        match taken {
            Taken::Kept(copy) => self.copies.extend(copy.map(|copy| (path.to_owned(), copy))),
            Taken::Aside(to) => {
                let shown = to.strip_prefix(root).unwrap_or(&to).to_string_lossy();
                self.said.insert(path.to_owned(), format!(" -> {shown}"));
                self.copies.insert(path.to_owned(), to);
            }
            Taken::Lost(kind) => drop(self.said.insert(path.to_owned(), lost(kind))),
        }
    }

    /// Deletes the copy of the forbidden version of `path`, to make room. Says whether it did.
    fn give_up(&mut self, path: &str) -> bool {
        let Some(copy) = self.copies.remove(path) else { return false };
        let folder = fs::symlink_metadata(&copy).map_or(true, |meta| meta.is_dir());
        if folder || fs::remove_file(&copy).is_err() {
            return false;
        }
        self.said.insert(path.to_owned(), lost(io::ErrorKind::StorageFull));
        true
    }
}

/// Takes back at once everything a command was not allowed to change. What it made is kept in
/// `quarantine`. Every entry is handled on its own: nothing a command does to one of them may stop
/// the others.
fn protect(root: &Path, targets: &[Change], blobs: &Blobs, quarantine: Option<&Path>, done: &mut Forbidden) {
    let mut moved = Moved::default();
    let keep = |path: &str| quarantine.map(|folder| folder.join(path));
    let mut stuck = BTreeSet::new();
    // Without a saved copy a git object is only named: moving it away would break the repository.
    let only_copy =
        |change: &Change| matches!(change.before, Some(Kind::File { hash: None, .. })) && is_git_object(&change.path);
    stuck.extend(targets.iter().filter(|c| only_copy(c)).map(|c| c.path.clone()));
    for change in targets.iter().filter(|c| c.after.is_some() && !only_copy(c)) {
        let both_folders = matches!(change.before, Some(Kind::Folder { .. })) && same_type(change);
        if both_folders || done.reverted.iter().any(|gone| under(&change.path, gone)) {
            continue;
        }
        match take_away(root, &change.path, keep(&change.path).as_deref()) {
            Ok(taken) => {
                moved.note(root, &change.path, taken);
                done.reverted.push(change.path.clone());
            }
            Err(_) => drop(stuck.insert(change.path.clone())),
        }
    }
    for change in targets.iter().filter(|c| !only_copy(c)) {
        let Some(kind) = &change.before else { continue };
        while let Some(blocking) = blocked_parent(root, &change.path) {
            let shown = blocking.strip_prefix(root).unwrap_or(&blocking).to_string_lossy().into_owned();
            match take_away(root, &shown, keep(&shown).as_deref()) {
                Ok(taken) => {
                    moved.note(root, &shown, taken);
                    // What is not simply in quarantine is said, also when only its place was needed.
                    if moved.said.contains_key(&shown) && !done.reverted.contains(&shown) {
                        done.reverted.push(shown);
                    }
                }
                Err(_) => break,
            }
        }
        let mut back = put_back(root, &change.path, kind, blobs);
        if back.as_ref().is_err_and(|error| no_room(error.kind())) && moved.give_up(&change.path) {
            back = put_back(root, &change.path, kind, blobs);
        }
        if back.is_err() {
            stuck.insert(change.path.clone());
            continue;
        }
        stuck.remove(&change.path);
        if !done.reverted.iter().any(|gone| under(&change.path, gone)) {
            done.reverted.push(change.path.clone());
        }
    }
    for path in &mut done.reverted {
        if let Some(said) = moved.said.get(path) {
            path.push_str(said);
        }
    }
    done.stuck.extend(stuck);
}

/// What could not be put back now, as on a full disk, stays in the record, so that `undo` can do it
/// when there is room.
fn left_to_undo(root: &Path, forbidden: Vec<Change>, stuck: &[String]) -> impl Iterator<Item = Change> {
    let saved = |kind: &Option<Kind>| matches!(kind, Some(Kind::File { hash: Some(_), .. } | Kind::Link { .. }));
    forbidden.into_iter().filter(move |change| saved(&change.before) && stuck.contains(&change.path)).map(
        |mut change| {
            if fs::symlink_metadata(root.join(&change.path)).is_err() {
                change.after = None;
            }
            change
        },
    )
}

/// Compares the workspace with its snapshot after a command and reverts what is forbidden. `stop`
/// ends only the reading of ordinary files, after everything forbidden is back.
pub(crate) fn settle(
    skip: Option<&Path>,
    snapshot: &Snapshot,
    blobs: &Blobs,
    quarantine: Option<&Path>,
    stop: &StopFlag,
) -> (Forbidden, ChangeSet) {
    let root = &snapshot.workspace;
    let mut done = Forbidden::default();
    let mut walked = walk(root, skip, Some(&snapshot.tree.rules), true);
    // Moving one thing away can show the next one, so it is looked at again. A few rounds are
    // enough unless moving does not help, and then the rest is named.
    for _ in 0..8 {
        let mut moved = false;
        for broken in &walked.broken {
            if let Some(path) = move_unreadable(root, &snapshot.tree, broken, quarantine) {
                done.reverted.push(path);
                moved = true;
            }
        }
        if !moved {
            break;
        }
        walked = walk(root, skip, Some(&snapshot.tree.rules), true);
    }
    done.stuck.extend(walked.broken.iter().map(|broken| broken.shown.clone()));
    let changes = compare(&snapshot.tree, &walked.tree);
    let (forbidden, rest) = sort_out(root, &snapshot.tree, &walked.tree, changes);
    // Forbidden files are taken back first, those that need no reading before all others.
    let (known, open) = known_first(forbidden.clone(), &snapshot.tree, &walked.tree);
    protect(root, &known, blobs, quarantine, &mut done);
    protect(root, &measure_open(root, open, &walked.tree, true), blobs, quarantine, &mut done);
    let mut changes = measure(root, rest, true, stop);
    changes.extend(left_to_undo(root, forbidden, &done.stuck));
    // A folder before what is in it, as `restore` needs.
    changes.sort_by(|a, b| a.path.cmp(&b.path));
    let mut units = BTreeSet::new();
    for change in &changes {
        let parts: Vec<&str> = change.path.split('/').collect();
        if let Some(at) = parts.iter().position(|part| is_git(part)) {
            units.insert(parts.get(..=at).unwrap_or_default().join("/"));
        }
    }
    let units = units.into_iter().map(|unit| (unit.clone(), digest_while(root, &unit, stop))).collect();
    // Stopped: nobody has checked what is in the record, so undo asks for `--force`.
    let unsure = stop.is_stopped();
    let units = if unsure { Vec::new() } else { units };
    let (intent_seq, workspace) = (snapshot.intent_seq, root.clone());
    let set = ChangeSet { intent_seq, workspace, changes, units, unsure, exact: false };
    (done, set)
}

/// Compares after an interruption and changes nothing: nobody knows which changes are the user's.
/// Returns the changed files a command must not change, and all changes for undo.
pub(crate) fn look(skip: Option<&Path>, snapshot: &Snapshot) -> (Vec<String>, ChangeSet) {
    let root = &snapshot.workspace;
    let walked = walk(root, skip, Some(&snapshot.tree.rules), false);
    let hidden = |path: &str| walked.broken.iter().any(|broken| under(path, &broken.shown));
    let mut changes = compare(&snapshot.tree, &walked.tree);
    changes.retain(|change| !hidden(&change.path));
    // Ordinary git work stays in the record: undo names it and leaves it.
    let (forbidden, _) = sort_out(root, &snapshot.tree, &walked.tree, changes.clone());
    let strict: BTreeSet<String> = forbidden.iter().map(|change| change.path.clone()).collect();
    let others = changes.into_iter().filter(|change| !strict.contains(&change.path)).collect();
    let (mut forbidden, open) = known_first(forbidden, &snapshot.tree, &walked.tree);
    forbidden.extend(measure_open(root, open, &walked.tree, false));
    let mut changes = measure(root, others, false, &StopFlag::default());
    changes.extend(forbidden.iter().cloned());
    // A folder before what is in it, as `restore` needs.
    changes.sort_by(|a, b| a.path.cmp(&b.path));
    let mut listed: Vec<String> = forbidden
        .into_iter()
        .filter(|change| !matches!(change.after, Some(Kind::Folder { .. })))
        .map(|change| change.path)
        .collect();
    listed.extend(walked.broken.iter().map(|broken| broken.shown.clone()));
    let (intent_seq, workspace) = (snapshot.intent_seq, root.clone());
    let set = ChangeSet { intent_seq, workspace, changes, units: Vec::new(), unsure: true, exact: false };
    (listed, set)
}

/// Is this git's or Vatra's own?
pub(crate) fn is_control(path: &str) -> bool {
    classify(path) == PathClass::Control
}

/// Does the folder hold files that are not saved for undo?
pub(crate) fn has_ignored(tree: &Tree) -> bool {
    tree.nodes.values().any(|node| node.ignored && !matches!(node.kind, Kind::Folder { .. }))
}

/// What is at a path now. `None` when nothing is there.
pub(crate) fn current(root: &Path, path: &str) -> Option<Kind> {
    current_while(root, path, &StopFlag::default())
}

fn current_while(root: &Path, path: &str, stop: &StopFlag) -> Option<Kind> {
    if let Some(blocking) = blocked_parent(root, path) {
        // Under a plain file there is nothing; behind a link there is something that is not ours.
        return fs::symlink_metadata(blocking).is_ok_and(|meta| meta.is_symlink()).then_some(Kind::Other);
    }
    let full = root.join(path);
    let meta = fs::symlink_metadata(&full).ok()?;
    let mut kind = node_of(&full, &meta, false).map_or(Kind::Other, |node| node.kind);
    if let Kind::File { hash, .. } = &mut kind {
        *hash = hash_while(&full, u64::MAX, stop).ok();
    }
    Some(kind)
}

/// Digest of everything in a folder.
pub(crate) fn digest(root: &Path, folder: &str) -> Hash {
    digest_while(root, folder, &StopFlag::default())
}

fn digest_while(root: &Path, folder: &str, stop: &StopFlag) -> Hash {
    let mut all = String::new();
    {
        let tree = walk(root, None, Some(&[]), true).tree;
        for path in tree.nodes.keys().filter(|path| under(path, folder)) {
            all.push_str(&format!("{path}\0{:?}\0", current_while(root, path, stop)));
        }
    }
    hash(all.as_bytes())
}

/// Can this change be taken back from what was saved?
pub(crate) fn restorable(change: &Change) -> bool {
    match &change.before {
        None => !change.ignored,
        Some(Kind::File { hash, .. }) => hash.is_some(),
        Some(Kind::Other) => false,
        Some(_) => !change.ignored || change.after.is_none(),
    }
}

/// Takes changes back. Returns what was restored, removed and left as it is.
pub(crate) fn restore(root: &Path, changes: &[&Change], blobs: &Blobs) -> (Vec<String>, Vec<String>, Vec<String>) {
    let (mut restored, mut removed, mut left) = (Vec::new(), Vec::new(), Vec::new());
    // What a command added goes first, the deepest first, so that folders are empty by then.
    for change in changes.iter().rev().filter(|c| c.after.is_some() && !same_type(c)) {
        let full = root.join(&change.path);
        if blocked_parent(root, &change.path).is_some() {
            left.push(change.path.clone());
            continue;
        }
        let done = match fs::symlink_metadata(&full) {
            Err(_) => continue,
            Ok(meta) if meta.is_dir() => insist(&full, || fs::remove_dir(&full)),
            Ok(_) => insist(&full, || fs::remove_file(&full)),
        };
        match done {
            Ok(()) if change.before.is_none() => removed.push(change.path.clone()),
            Ok(()) => {}
            Err(_) => left.push(change.path.clone()),
        }
    }
    for change in changes {
        let Some(kind) = &change.before else { continue };
        match put_back(root, &change.path, kind, blobs) {
            Ok(()) => restored.push(change.path.clone()),
            Err(_) => left.push(change.path.clone()),
        }
    }
    (restored, removed, left)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn undo_is_not_promised_above_the_caps() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("a"), "1234").unwrap();
        fs::write(dir.path().join("b"), "1234").unwrap();
        assert!(fits(dir.path(), Caps { files: 2, bytes: 8 }));
        assert!(!fits(dir.path(), Caps { files: 1, bytes: 8 }));
        assert!(!fits(dir.path(), Caps { files: 2, bytes: 7 }));
        // Ignored files are not saved, so they do not count.
        fs::write(dir.path().join(".gitignore"), "b\n").unwrap();
        assert!(fits(dir.path(), Caps { files: 2, bytes: 8 }));
    }

    #[test]
    fn git_objects_do_not_decide_whether_a_command_can_be_undone() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir_all(dir.path().join(".git/objects/ab")).unwrap();
        for name in 0..5 {
            fs::write(dir.path().join(format!(".git/objects/ab/{name}")), "object").unwrap();
        }
        fs::write(dir.path().join("a"), "1234").unwrap();
        assert!(fits(dir.path(), Caps { files: 1, bytes: 4 }));
    }

    #[cfg(unix)]
    fn hash_of(tree: &Tree, path: &str) -> Hash {
        let Kind::File { hash: Some(hash), .. } = &tree.nodes[path].kind else { panic!("no hash") };
        *hash
    }

    #[cfg(unix)]
    /// Pretends that `tree` says `other` about `a`, taken long after the file was written.
    fn old_claim(mut tree: Tree, other: Hash, age: i128) -> Tree {
        if let Kind::File { hash, .. } = &mut tree.nodes.get_mut("a").unwrap().kind {
            *hash = Some(other);
        }
        tree.taken_ns += age;
        tree
    }

    #[cfg(unix)]
    #[test]
    fn a_file_is_read_again_unless_its_stamp_is_old_and_the_same() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("a");
        fs::write(&file, "1111").unwrap();
        fs::write(dir.path().join("b"), "another").unwrap();
        let mut blobs = Blobs::default();
        let first = take(dir.path(), None, &mut blobs, true, None).unwrap();
        let (own, other) = (hash_of(&first, "a"), hash_of(&first, "b"));
        let again =
            |known: &Tree, blobs: &mut Blobs| hash_of(&take(dir.path(), None, blobs, true, Some(known)).unwrap(), "a");

        // Fresh at the time: a later write in the same tick could have the same stamp.
        let fresh = old_claim(take(dir.path(), None, &mut blobs, true, None).unwrap(), other, 0);
        assert_eq!(again(&fresh, &mut blobs), own);
        // Old and the same: not read.
        let settled = old_claim(take(dir.path(), None, &mut blobs, true, None).unwrap(), other, 10 * SETTLED_NS);
        assert_eq!(again(&settled, &mut blobs), other);

        // Same size, same name, and the time of the last write set back, as an attacker would.
        let written = fs::metadata(&file).unwrap().modified().unwrap();
        fs::write(&file, "2222").unwrap();
        fs::File::options().write(true).open(&file).unwrap().set_modified(written).unwrap();
        assert_eq!(again(&settled, &mut blobs), hash(b"2222"));
    }

    #[test]
    fn coarse_file_times_are_never_trusted() {
        let stamp = |changed_ns| Stamp { size: 1, inode: 1, modified_ns: 0, changed_ns };
        assert!(stamp(1_000_000_007).settled(100 * SETTLED_NS));
        assert!(!stamp(1_000_000_000).settled(100 * SETTLED_NS));
        assert!(!stamp(1_230_000_000).settled(100 * SETTLED_NS));
        assert!(!stamp(1_000_000_007).settled(1_000_000_007 + SETTLED_NS - 1));
    }

    #[cfg(unix)]
    #[test]
    fn a_copy_to_another_disk_keeps_links_as_links() {
        let dir = tempfile::tempdir().unwrap();
        let from = dir.path().join("from");
        fs::create_dir(&from).unwrap();
        std::os::unix::fs::symlink("nowhere", from.join("link")).unwrap();
        copy_tree(&from, &dir.path().join("to")).unwrap();
        assert_eq!(fs::read_link(dir.path().join("to/link")).unwrap(), Path::new("nowhere"));
        copy_tree(&from.join("link"), &dir.path().join("one")).unwrap();
        assert_eq!(fs::read_link(dir.path().join("one")).unwrap(), Path::new("nowhere"));
    }

    #[cfg(unix)]
    #[test]
    fn what_cannot_be_copied_is_an_error() {
        let dir = tempfile::tempdir().unwrap();
        let pipe = dir.path().join("pipe");
        assert!(std::process::Command::new("mkfifo").arg(&pipe).status().unwrap().success());
        assert!(copy_tree(&pipe, &dir.path().join("copy")).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn a_file_with_a_second_name_is_never_emptied() {
        let dir = tempfile::tempdir().unwrap();
        let (one, two) = (dir.path().join("one"), dir.path().join("two"));
        fs::write(&one, "wanted").unwrap();
        fs::hard_link(&one, &two).unwrap();
        assert!(cut(&two).is_err());
        assert_eq!(fs::read_to_string(&one).unwrap(), "wanted");
        fs::remove_file(&two).unwrap();
        cut(&one).unwrap();
        assert_eq!(fs::read_to_string(&one).unwrap(), "");
    }
}
