//! The workspace before and after a command: what changed, what must be put back at once, and what
//! `vatra undo` can take back (decisions 0005 and 0008).

use std::{
    collections::{BTreeMap, BTreeSet},
    ffi::OsString,
    fs, io,
    path::{Path, PathBuf},
};

use ignore::gitignore::{Gitignore, GitignoreBuilder};
use serde::{Deserialize, Serialize};
use vatra_contracts::{Hash, PathClass};
use vatra_guard::classify;

use crate::{
    blobs::Blobs,
    files::{clear_locks, hash, hash_file, mode_of, open_nofollow, set_mode, write_new},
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
        to: PathBuf,
    },
    /// Pipes, sockets and anything behind a link.
    Other,
}

/// Cheap proof that a file was not written to. The change time cannot be set back by a program.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Stamp {
    size: u64,
    inode: u64,
    modified_ns: i128,
    changed_ns: i128,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct Node {
    kind: Kind,
    stamp: Option<Stamp>,
    size: u64,
    ignored: bool,
}

/// Paths are relative, with `/`. A folder sorts before what is in it.
#[derive(Debug, Default, Serialize, Deserialize)]
pub(crate) struct Tree {
    nodes: BTreeMap<String, Node>,
    /// The ignore files as they were before the command: folder and content.
    rules: Vec<(String, String)>,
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
    for node in tree.nodes.values().filter(|node| !node.ignored && matches!(node.kind, Kind::File { .. })) {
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
/// not change are saved.
pub(crate) fn take(root: &Path, skip: Option<&Path>, blobs: &mut Blobs, undoable: bool) -> io::Result<Tree> {
    let mut tree = walk_all(root, skip)?;
    let linked = linked(&tree);
    for (path, node) in &mut tree.nodes {
        if let Kind::File { hash, .. } = &mut node.kind {
            let protected = protected(path, &linked) && !(is_git_object(path) && node.stamp.is_some());
            if protected || (undoable && !node.ignored) {
                *hash = Some(blobs.save(&root.join(path))?);
            }
        }
    }
    Ok(tree)
}

fn hash_anyway(path: &Path) -> io::Result<Hash> {
    match hash_file(path) {
        Err(error) if error.kind() == io::ErrorKind::PermissionDenied => {
            clear_locks(path);
            set_mode(path, mode_of(&fs::symlink_metadata(path)?) | 0o400)?;
            hash_file(path)
        }
        other => other,
    }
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

fn diff_of(root: &Path, before: &Tree, now: &Tree, repair: bool) -> Vec<Change> {
    let paths: BTreeSet<&String> = before.nodes.keys().chain(now.nodes.keys()).collect();
    let mut changes = Vec::new();
    for path in paths {
        let (old, new) = (before.nodes.get(path), now.nodes.get(path));
        let ignored = old.or(new).is_some_and(|node| node.ignored);
        let after = match new {
            None => None,
            Some(new) => {
                if let Some(old) = old
                    && old.stamp.is_some()
                    && old.stamp == new.stamp
                    && matches!((&old.kind, &new.kind), (Kind::File { .. }, Kind::File { .. }))
                {
                    continue;
                }
                let mut kind = new.kind.clone();
                if let Kind::File { hash, .. } = &mut kind
                    && !ignored
                {
                    let full = root.join(path);
                    // A file that cannot be read counts as changed.
                    *hash = if repair { hash_anyway(&full) } else { hash_file(&full) }.ok();
                }
                Some(kind)
            }
        };
        let before_kind = old.map(|node| node.kind.clone());
        let same = match (&before_kind, &after) {
            // A file whose content was not saved cannot be proven unchanged.
            (Some(Kind::File { hash: None, .. }), _) => false,
            (old, new) => old == new,
        };
        if !same {
            changes.push(Change { path: path.clone(), before: before_kind, after, ignored });
        }
    }
    changes
}

/// Moves something out of the way without losing it.
fn move_aside(from: &Path, keep: Option<&Path>) -> io::Result<()> {
    insist(from, || move_once(from, keep))
}

fn move_once(from: &Path, keep: Option<&Path>) -> io::Result<()> {
    let meta = fs::symlink_metadata(from)?;
    if let Some(keep) = keep {
        if let Some(parent) = keep.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut free = keep.to_path_buf();
        let mut number = 1;
        while fs::symlink_metadata(&free).is_ok() {
            free = PathBuf::from(format!("{}.{number}", keep.display()));
            number += 1;
        }
        // Renaming fails across file systems; then it is copied.
        if fs::rename(from, &free).is_ok() {
            return Ok(());
        }
        copy_tree(from, &free)?;
    }
    if meta.is_dir() { fs::remove_dir_all(from) } else { fs::remove_file(from) }
}

fn copy_tree(from: &Path, to: &Path) -> io::Result<()> {
    let meta = fs::symlink_metadata(from)?;
    if meta.is_dir() {
        fs::create_dir(to)?;
        for entry in fs::read_dir(from)? {
            let name = entry?.file_name();
            copy_tree(&from.join(&name), &to.join(&name))?;
        }
    } else if meta.is_file() {
        fs::copy(from, to)?;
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
            write_new(&temporary, &content, *mode)?;
            fs::rename(&temporary, full)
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

/// The changes a command must not make, and the others.
fn sort_out(root: &Path, before: &Tree, changes: Vec<Change>) -> (Vec<Change>, Vec<Change>) {
    let linked = linked(before);
    let bare = bare_repositories(root, &changes);
    // A git folder that appeared, vanished or was replaced is put back as one piece.
    let units: Vec<String> = changes
        .iter()
        .filter(|c| !same_type(c) && c.path.rsplit('/').next().is_some_and(is_git))
        .map(|c| c.path.clone())
        .collect();
    changes.into_iter().partition(|c| {
        protected(&c.path, &linked) || is_bare_part(&c.path, &bare) || units.iter().any(|unit| under(&c.path, unit))
    })
}

/// Takes back at once everything a command was not allowed to change. What it made is kept in
/// `quarantine`. Every entry is handled on its own: nothing a command does to one of them may stop
/// the others. Returns the changes that are left.
fn protect(
    root: &Path,
    before: &Tree,
    changes: Vec<Change>,
    blobs: &Blobs,
    quarantine: Option<&Path>,
    done: &mut Forbidden,
) -> Vec<Change> {
    let (targets, rest) = sort_out(root, before, changes);
    let keep = |path: &str| quarantine.map(|folder| folder.join(path));
    let mut stuck = BTreeSet::new();
    for change in targets.iter().filter(|c| c.after.is_some()) {
        let both_folders = matches!(change.before, Some(Kind::Folder { .. })) && same_type(change);
        if both_folders || done.reverted.iter().any(|moved| under(&change.path, moved)) {
            continue;
        }
        match move_aside(&root.join(&change.path), keep(&change.path).as_deref()) {
            Ok(()) => done.reverted.push(change.path.clone()),
            Err(_) => drop(stuck.insert(change.path.clone())),
        }
    }
    for change in &targets {
        let Some(kind) = &change.before else { continue };
        while let Some(blocking) = blocked_parent(root, &change.path) {
            let shown = blocking.strip_prefix(root).unwrap_or(&blocking).to_string_lossy().into_owned();
            if move_aside(&blocking, keep(&shown).as_deref()).is_err() {
                break;
            }
        }
        if put_back(root, &change.path, kind, blobs).is_err() {
            stuck.insert(change.path.clone());
            continue;
        }
        stuck.remove(&change.path);
        if !done.reverted.iter().any(|moved| under(&change.path, moved)) {
            done.reverted.push(change.path.clone());
        }
    }
    done.stuck.extend(stuck);
    rest
}

/// Compares the workspace with its snapshot after a command and reverts what is forbidden.
pub(crate) fn settle(
    skip: Option<&Path>,
    snapshot: &Snapshot,
    blobs: &Blobs,
    quarantine: Option<&Path>,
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
    let changes = diff_of(root, &snapshot.tree, &walked.tree, true);
    let changes = protect(root, &snapshot.tree, changes, blobs, quarantine, &mut done);
    let mut units = BTreeSet::new();
    for change in &changes {
        let parts: Vec<&str> = change.path.split('/').collect();
        if let Some(at) = parts.iter().position(|part| is_git(part)) {
            units.insert(parts.get(..=at).unwrap_or_default().join("/"));
        }
    }
    let units = units.into_iter().map(|unit| (unit.clone(), digest(root, &unit))).collect();
    let set = ChangeSet { intent_seq: snapshot.intent_seq, workspace: root.clone(), changes, units, unsure: false };
    (done, set)
}

/// Compares after an interruption and changes nothing: nobody knows which changes are the user's.
/// Returns the changed files a command must not change, and all changes for undo.
pub(crate) fn look(skip: Option<&Path>, snapshot: &Snapshot) -> (Vec<String>, ChangeSet) {
    let root = &snapshot.workspace;
    let walked = walk(root, skip, Some(&snapshot.tree.rules), false);
    let hidden = |path: &str| walked.broken.iter().any(|broken| under(path, &broken.shown));
    let mut changes = diff_of(root, &snapshot.tree, &walked.tree, false);
    changes.retain(|change| !hidden(&change.path));
    let (forbidden, _) = sort_out(root, &snapshot.tree, changes.clone());
    let mut listed: Vec<String> = forbidden
        .into_iter()
        .filter(|change| !matches!(change.after, Some(Kind::Folder { .. })))
        .map(|change| change.path)
        .collect();
    listed.extend(walked.broken.iter().map(|broken| broken.shown.clone()));
    let (intent_seq, workspace) = (snapshot.intent_seq, root.clone());
    let set = ChangeSet { intent_seq, workspace, changes, units: Vec::new(), unsure: true };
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
    if let Some(blocking) = blocked_parent(root, path) {
        // Under a plain file there is nothing; behind a link there is something that is not ours.
        return fs::symlink_metadata(blocking).is_ok_and(|meta| meta.is_symlink()).then_some(Kind::Other);
    }
    let full = root.join(path);
    let meta = fs::symlink_metadata(&full).ok()?;
    let mut kind = node_of(&full, &meta, false).map_or(Kind::Other, |node| node.kind);
    if let Kind::File { hash, .. } = &mut kind {
        *hash = hash_file(&full).ok();
    }
    Some(kind)
}

/// Digest of everything in a folder.
pub(crate) fn digest(root: &Path, folder: &str) -> Hash {
    let mut all = String::new();
    {
        let tree = walk(root, None, Some(&[]), true).tree;
        for path in tree.nodes.keys().filter(|path| under(path, folder)) {
            all.push_str(&format!("{path}\0{:?}\0", current(root, path)));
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
}
