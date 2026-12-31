//! Questions about the folder of a session. Nothing outside it, nothing of `.git` or `.pahreba`, and no
//! file that may hold secrets is shown.
//!
//! The folder is changed by programs we do not trust, also while we look. So links are resolved first,
//! the result is judged, and then it is opened one step at a time without following any link.

use std::{
    fs::{self, File},
    io::{self, Read},
    path::{Component, Path, PathBuf},
};

use pahreba_contracts::{
    PathClass,
    gateway::{GatewayError, Query, Reply, TreeEntry},
};
use pahreba_guard::classify;

use crate::{git, state::Shared};

const MAX_FILE: u64 = 1024 * 1024;
const MAX_ENTRIES: usize = 5000;

/// The folder a session may be started in: a real, absolute folder that holds no secrets and is not
/// ours.
pub fn start_folder(shared: &Shared, folder: &Path) -> Option<PathBuf> {
    if !folder.is_absolute() {
        return None;
    }
    let real = fs::canonicalize(folder).ok()?;
    let ours = [&shared.folder, &shared.sessions]
        .into_iter()
        .any(|own| fs::canonicalize(own).is_ok_and(|own| real.starts_with(own)));
    (real.is_dir() && classify(real.to_str()?) != PathClass::Secret && !ours).then_some(real)
}

/// Why a path inside the folder is not shown, judged by its names.
fn barred(relative: &str) -> Option<GatewayError> {
    let hidden = |part: &str| {
        let part = part.trim_end_matches(['.', ' ']);
        part.eq_ignore_ascii_case(".git") || part.eq_ignore_ascii_case(".pahreba")
    };
    match classify(relative) {
        PathClass::Secret => Some(GatewayError::SecretFile),
        PathClass::Control => Some(GatewayError::NotAllowed),
        _ if relative.split('/').any(hidden) => Some(GatewayError::NotAllowed),
        _ => None,
    }
}

/// The folder of one session.
pub struct Root {
    pub path: PathBuf,
    /// Our own folders, which may lie inside: tokens and histories.
    denied: Vec<PathBuf>,
}

impl Root {
    fn of(shared: &Shared, session: &str) -> Result<Self, GatewayError> {
        let all = pahreba_host::list(&shared.sessions).map_err(|_| GatewayError::Failed)?;
        let info = all.into_iter().find(|s| s.id == session).ok_or(GatewayError::NoSession)?;
        Self::at(Path::new(&info.folder), &[&shared.folder, &shared.sessions])
    }

    fn at(folder: &Path, denied: &[&Path]) -> Result<Self, GatewayError> {
        let path = fs::canonicalize(folder).map_err(|_| GatewayError::BadFolder)?;
        let secret = path.to_str().is_none_or(|p| classify(p) == PathClass::Secret);
        if !folder.is_absolute() || !path.is_dir() || secret {
            return Err(GatewayError::BadFolder);
        }
        let denied = denied.iter().filter_map(|p| fs::canonicalize(p).ok()).collect();
        Ok(Self { path, denied })
    }

    /// The real place of a relative path, itself relative to the root. Refuses what must not be seen.
    pub fn resolve(&self, relative: &str) -> Result<PathBuf, GatewayError> {
        let plain = |part: &str| !matches!(part, "" | "." | "..") && !part.contains(['\\', '\0']);
        if !relative.is_empty() && !relative.split('/').all(plain) {
            return Err(GatewayError::NotAllowed);
        }
        if let Some(why) = barred(relative) {
            return Err(why);
        }
        let real = fs::canonicalize(self.path.join(relative)).map_err(|_| GatewayError::Failed)?;
        let inside = real.strip_prefix(&self.path).map_err(|_| GatewayError::NotAllowed)?;
        if self.denied.iter().any(|d| real.starts_with(d)) {
            return Err(GatewayError::NotAllowed);
        }
        let shown = inside.to_str().ok_or(GatewayError::NotAllowed)?.replace('\\', "/");
        match barred(&shown) {
            Some(why) => Err(why),
            None => Ok(inside.to_owned()),
        }
    }

    /// Opens a resolved path. A link put in the way since then makes it fail.
    #[cfg(unix)]
    pub fn open(&self, inside: &Path) -> Result<File, GatewayError> {
        use rustix::fs::{Mode, OFlags, open, openat};
        // NONBLOCK, so that a pipe in the folder cannot hold us.
        let flags = OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC | OFlags::NONBLOCK;
        let mut at = open(&self.path, flags | OFlags::DIRECTORY, Mode::empty()).map_err(|_| GatewayError::Failed)?;
        for part in inside.components() {
            let Component::Normal(name) = part else { return Err(GatewayError::NotAllowed) };
            at = openat(&at, name, flags, Mode::empty()).map_err(|_| GatewayError::Failed)?;
        }
        Ok(File::from(at))
    }

    /// UNVERIFIED: without the step by step opening, a folder swapped for a link just now is followed.
    #[cfg(windows)]
    pub fn open(&self, inside: &Path) -> Result<File, GatewayError> {
        if !inside.components().all(|part| matches!(part, Component::Normal(_))) {
            return Err(GatewayError::NotAllowed);
        }
        File::open(self.path.join(inside)).map_err(|_| GatewayError::Failed)
    }

    /// The start of a regular file and its whole size.
    pub fn read(&self, relative: &str) -> Result<(Vec<u8>, u64), GatewayError> {
        let file = self.open(&self.resolve(relative)?)?;
        let meta = file.metadata().map_err(|_| GatewayError::Failed)?;
        if !meta.is_file() {
            return Err(GatewayError::Failed);
        }
        // A second name could be an innocent one for a secret file elsewhere.
        if names_of(&file).map_err(|_| GatewayError::Failed)? > 1 {
            return Err(GatewayError::SecretFile);
        }
        let mut bytes = Vec::new();
        file.take(MAX_FILE).read_to_end(&mut bytes).map_err(|_| GatewayError::Failed)?;
        Ok((bytes, meta.len()))
    }

    #[cfg(unix)]
    fn names(&self, inside: &Path) -> Result<Vec<String>, GatewayError> {
        let folder = self.open(inside)?;
        let entries = rustix::fs::Dir::read_from(&folder).map_err(|_| GatewayError::Failed)?;
        Ok(entries.filter_map(|e| e.ok()?.file_name().to_str().ok().map(str::to_owned)).collect())
    }

    #[cfg(windows)]
    fn names(&self, inside: &Path) -> Result<Vec<String>, GatewayError> {
        let entries = fs::read_dir(self.path.join(inside)).map_err(|_| GatewayError::Failed)?;
        Ok(entries.filter_map(|e| e.ok()?.file_name().into_string().ok()).collect())
    }

    fn tree(&self, relative: &str) -> Result<Vec<TreeEntry>, GatewayError> {
        let inside = self.resolve(relative)?;
        let mut entries: Vec<TreeEntry> = self
            .names(&inside)?
            .into_iter()
            .filter(|name| name != "." && name != "..")
            .filter_map(|name| {
                let path = if relative.is_empty() { name.clone() } else { format!("{relative}/{name}") };
                // What may not be opened is not listed either.
                let real = self.path.join(self.resolve(&path).ok()?);
                Some(TreeEntry { folder: real.is_dir(), name })
            })
            .take(MAX_ENTRIES)
            .collect();
        entries.sort_by(|a, b| (!a.folder, &a.name).cmp(&(!b.folder, &b.name)));
        Ok(entries)
    }

    fn file(&self, relative: &str) -> Result<Reply, GatewayError> {
        let (bytes, size) = self.read(relative)?;
        let cut = size > bytes.len() as u64;
        Ok(Reply::File { text: text_of(bytes, cut), bytes: size, cut })
    }
}

/// The bytes as text, or `None` for what is not text. A cut may fall inside a character.
pub fn text_of(mut bytes: Vec<u8>, cut: bool) -> Option<String> {
    if bytes.contains(&0) {
        return None;
    }
    if cut
        && let Err(error) = std::str::from_utf8(&bytes)
        && error.error_len().is_none()
    {
        bytes.truncate(error.valid_up_to());
    }
    String::from_utf8(bytes).ok()
}

fn folders(shared: &Shared) -> Result<Reply, GatewayError> {
    let all = pahreba_host::list(&shared.sessions).map_err(|_| GatewayError::Failed)?;
    let mut folders = Vec::new();
    // Newest first.
    for info in all.into_iter().rev() {
        if !folders.contains(&info.folder) && Path::new(&info.folder).is_dir() {
            folders.push(info.folder);
        }
    }
    Ok(Reply::Folders { folders })
}

fn reply(shared: &Shared, query: Query) -> Result<Reply, GatewayError> {
    match query {
        Query::Changes { session } => {
            let root = Root::of(shared, &session)?;
            let (diff, cut) = git::changes(&root, &shared.folder)?;
            Ok(Reply::Changes { diff, cut })
        }
        Query::Tree { session, path } => Ok(Reply::Tree { entries: Root::of(shared, &session)?.tree(&path)? }),
        Query::File { session, path } => Root::of(shared, &session)?.file(&path),
        Query::Folders => folders(shared),
    }
}

pub fn answer(shared: &Shared, query: Query) -> Reply {
    reply(shared, query).unwrap_or_else(|code| Reply::Failed { code, detail: code.to_string() })
}

/// How many names an open file has.
pub fn names_of(file: &File) -> io::Result<u64> {
    #[cfg(unix)]
    return file.metadata().map(|meta| std::os::unix::fs::MetadataExt::nlink(&meta));
    #[cfg(windows)]
    return winapi_util::file::information(file).map(|info| info.number_of_links());
}
