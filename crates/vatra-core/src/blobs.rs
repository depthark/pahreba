//! Saved file contents, named by their hash. Used by undo and to put protected files back.

use std::{
    collections::HashMap,
    fs, io,
    path::{Path, PathBuf},
};

use vatra_contracts::Hash;

use crate::files::{hash, hash_file, hex, set_mode};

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
            Self::Folder(folder) => {
                let name = hash_file(source)?;
                if folder.join(hex(&name)).exists() {
                    return Ok(name);
                }
                let temporary = folder.join(format!("tmp-{}", std::process::id()));
                let _ = fs::remove_file(&temporary);
                reflink_copy::reflink_or_copy(source, &temporary)?;
                set_mode(&temporary, 0o600)?;
                // Named after what was copied, which is what a later read can check.
                let name = hash_file(&temporary)?;
                fs::rename(&temporary, folder.join(hex(&name)))?;
                Ok(name)
            }
        }
    }

    pub fn load(&self, name: &Hash) -> io::Result<Vec<u8>> {
        let bytes = match self {
            Self::Memory(map) => map.get(name).cloned().ok_or_else(|| io::Error::other("content was not saved"))?,
            Self::Folder(folder) => fs::read(folder.join(hex(name)))?,
        };
        if hash(&bytes) == *name { Ok(bytes) } else { Err(io::Error::other("the saved copy is damaged")) }
    }
}
