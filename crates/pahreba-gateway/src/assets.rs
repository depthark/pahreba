//! The files of the app, from a folder or from a table built into the program.

use std::{fs, io::Read, path::PathBuf};

/// Largest file of the app that is served.
const MAX_ASSET: u64 = 16 * 1024 * 1024;

/// Gives the bytes of a file of the app. `path` has plain segments joined by `/`: no empty one, none
/// that starts with a dot, no `\` or `%`.
pub trait Assets: Send + Sync {
    fn get(&self, path: &str) -> Option<Vec<u8>>;
}

/// No app: only the socket and the small HTTP calls.
pub struct NoAssets;

impl Assets for NoAssets {
    fn get(&self, _: &str) -> Option<Vec<u8>> {
        None
    }
}

/// A table of names and bytes, usually made with `include_bytes!`.
pub struct Embedded(pub &'static [(&'static str, &'static [u8])]);

impl Assets for Embedded {
    fn get(&self, path: &str) -> Option<Vec<u8>> {
        self.0.iter().find(|(name, _)| *name == path).map(|(_, bytes)| bytes.to_vec())
    }
}

/// The files below one folder. Links that lead out of it are not followed.
pub struct Folder(pub PathBuf);

impl Assets for Folder {
    fn get(&self, path: &str) -> Option<Vec<u8>> {
        let root = fs::canonicalize(&self.0).ok()?;
        let real = fs::canonicalize(root.join(path)).ok()?;
        if !real.starts_with(&root) || !real.is_file() {
            return None;
        }
        let mut bytes = Vec::new();
        fs::File::open(real).ok()?.take(MAX_ASSET + 1).read_to_end(&mut bytes).ok()?;
        (bytes.len() as u64 <= MAX_ASSET).then_some(bytes)
    }
}
