//! Saved file contents, named by their hash. Used by undo and to put protected files back.

use std::{
    collections::HashMap,
    fs, io,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
    thread,
};

use stayput_contracts::Hash;

use crate::files::{hash, hash_file, hex, set_mode};

/// Saving is mostly waiting for the file system, so several files are saved at once.
const SAVERS: usize = 8;

#[derive(Debug)]
pub(crate) enum Blobs {
    /// For the journal in memory.
    Memory(HashMap<Hash, Vec<u8>>),
    Folder(PathBuf),
}

impl Default for Blobs {
    fn default() -> Self {
        Self::Memory(HashMap::new())
    }
}

impl Blobs {
    /// Keeps the content of a file and returns its hash. Uses a reflink where the system has one.
    pub fn save(&mut self, source: &Path) -> io::Result<Hash> {
        match self {
            Self::Memory(map) => {
                let bytes = fs::read(source)?;
                let name = hash(&bytes);
                map.insert(name, bytes);
                Ok(name)
            }
            Self::Folder(folder) => save_in(folder, source),
        }
    }

    /// Like [`Blobs::save`] for many files, in the same order. Fails when one of them fails.
    pub fn save_all(&mut self, sources: &[PathBuf]) -> io::Result<Vec<Hash>> {
        let folder = match self {
            Self::Folder(folder) if sources.len() > SAVERS => folder.clone(),
            _ => return sources.iter().map(|source| self.save(source)).collect(),
        };
        let share = sources.len().div_ceil(SAVERS);
        thread::scope(|scope| {
            let savers: Vec<_> = sources
                .chunks(share)
                .map(|part| {
                    let folder = &folder;
                    scope.spawn(move || {
                        part.iter().map(|source| save_in(folder, source)).collect::<io::Result<Vec<_>>>()
                    })
                })
                .collect();
            let mut all = Vec::with_capacity(sources.len());
            for saver in savers {
                all.extend(saver.join().map_err(|_| io::Error::other("saving stopped unexpectedly"))??);
            }
            Ok(all)
        })
    }

    /// Is this content still kept?
    pub fn has(&self, name: &Hash) -> bool {
        match self {
            Self::Memory(map) => map.contains_key(name),
            Self::Folder(folder) => folder.join(hex(name)).exists(),
        }
    }

    pub fn load(&self, name: &Hash) -> io::Result<Vec<u8>> {
        let bytes = match self {
            Self::Memory(map) => map.get(name).cloned().ok_or_else(|| io::Error::other("content was not saved"))?,
            Self::Folder(folder) => fs::read(folder.join(hex(name)))?,
        };
        if hash(&bytes) == *name { Ok(bytes) } else { Err(io::Error::other("the saved copy is damaged")) }
    }

    /// Makes `to` a clone of saved content. The caller has checked the content with [`Blobs::load`].
    pub fn clone_to(&self, name: &Hash, to: &Path) -> io::Result<()> {
        match self {
            Self::Memory(_) => Err(io::Error::other("there is no saved file to clone")),
            Self::Folder(folder) => reflink_copy::reflink(folder.join(hex(name)), to),
        }
    }
}

fn save_in(folder: &Path, source: &Path) -> io::Result<Hash> {
    let name = hash_file(source)?;
    if folder.join(hex(&name)).exists() {
        return Ok(name);
    }
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let temporary = folder.join(format!("tmp-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
    let _ = fs::remove_file(&temporary);
    let copy = || -> io::Result<Hash> {
        reflink_copy::reflink_or_copy(source, &temporary)?;
        set_mode(&temporary, 0o600)?;
        // Named after what was copied, which is what a later read can check.
        let name = hash_file(&temporary)?;
        fs::rename(&temporary, folder.join(hex(&name)))?;
        Ok(name)
    };
    let saved = copy();
    // A half written copy, as on a full disk, only takes room.
    if saved.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    saved
}
