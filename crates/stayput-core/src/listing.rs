//! How the file list of a snapshot is kept in the journal (finding 4). A command changes few files,
//! so the list is cut into parts that are stored once by their hash: an unchanged part costs one
//! hash in the manifest. The snapshot entry, which is in the hash chain, holds the hash of the
//! manifest, the manifest holds the hashes of the parts, and every read checks them.

use std::{
    collections::{BTreeMap, HashSet},
    path::{Path, PathBuf},
};

use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use stayput_contracts::Hash;

use crate::{
    chain,
    files::hash,
    snapshot::{Node, Snapshot, Tree},
    store::StoreError,
};

/// A part ends after a path whose hash says so, on average every this many. So a new file moves no
/// other boundary.
const PART: u8 = 64;

/// The snapshot entry as it is written.
#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct Listed {
    pub intent_seq: u64,
    pub workspace: PathBuf,
    tree: Stored,
    #[serde(default)]
    taken_ns: i128,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(untagged)]
enum Stored {
    /// The hash of the manifest.
    Parts(Hash),
    /// The whole list in the entry: the journal in memory, and journals of earlier versions.
    Whole(Tree),
}

#[derive(Serialize, Deserialize)]
struct Manifest {
    parts: Vec<Hash>,
    rules: Vec<(String, String)>,
}

/// A part with its name.
pub(crate) type Part = (Hash, Vec<u8>);

fn part(value: &impl Serialize) -> serde_json::Result<Part> {
    let bytes = serde_json::to_vec(value)?;
    Ok((hash(&bytes), bytes))
}

/// The entry and the parts it needs.
pub(crate) fn pack(snapshot: &Snapshot) -> serde_json::Result<(Listed, Vec<Part>)> {
    let mut parts = Vec::new();
    let mut held: Vec<(&String, &Node)> = Vec::new();
    for (path, node) in &snapshot.tree.nodes {
        held.push((path, node));
        if hash(path.as_bytes())[0].is_multiple_of(PART) {
            parts.push(part(&std::mem::take(&mut held))?);
        }
    }
    if !held.is_empty() {
        parts.push(part(&held)?);
    }
    let names = parts.iter().map(|(name, _)| *name).collect();
    let manifest = part(&Manifest { parts: names, rules: snapshot.tree.rules.clone() })?;
    let listed = Listed {
        intent_seq: snapshot.intent_seq,
        workspace: snapshot.workspace.clone(),
        tree: Stored::Parts(manifest.0),
        taken_ns: snapshot.tree.taken_ns,
    };
    parts.push(manifest);
    Ok((listed, parts))
}

/// The snapshot of an entry, read back and checked. `None` when a part is missing or changed.
pub(crate) fn unpack(conn: Option<&Connection>, listed: Listed) -> Option<Snapshot> {
    let mut tree = match listed.tree {
        Stored::Whole(tree) => tree,
        Stored::Parts(name) => {
            let manifest: Manifest = read(conn?, &name)?;
            let mut nodes = BTreeMap::new();
            for name in &manifest.parts {
                nodes.extend(read::<Vec<(String, Node)>>(conn?, name)?);
            }
            Tree { nodes, rules: manifest.rules, taken_ns: 0 }
        }
    };
    tree.taken_ns = listed.taken_ns;
    Some(Snapshot { intent_seq: listed.intent_seq, workspace: listed.workspace, tree })
}

fn read<T: serde::de::DeserializeOwned>(conn: &Connection, name: &Hash) -> Option<T> {
    let bytes = chain::part(conn, name).ok().flatten()?;
    (hash(&bytes) == *name).then(|| serde_json::from_slice(&bytes).ok())?
}

/// The newest list of this folder, to know which files cannot have changed since. Anything wrong
/// means that there is none, and every file is read.
pub(crate) fn latest(conn: &Connection, workspace: &Path) -> Option<Tree> {
    let row = chain::latest_snapshot(conn, workspace).ok()??;
    let listed: Listed = serde_json::from_slice(&row).ok()?;
    (listed.workspace == workspace).then(|| unpack(Some(conn), listed))?.map(|snapshot| snapshot.tree)
}

/// Is every list that the journal names there and unchanged?
pub(crate) fn check(conn: &Connection) -> Result<(), StoreError> {
    let mut good: HashSet<Hash> = HashSet::new();
    let rows = chain::rows(conn, None, chain::SNAPSHOT).map_err(|error| chain::sql_error(&error, 0))?;
    for row in rows {
        let damaged = || StoreError::Damaged { seq: row.seq };
        let listed: Listed = serde_json::from_slice(&row.payload).map_err(|_| damaged())?;
        let Stored::Parts(name) = listed.tree else { continue };
        if good.contains(&name) {
            continue;
        }
        let manifest: Manifest = read(conn, &name).ok_or_else(damaged)?;
        for part in &manifest.parts {
            if !good.contains(part) {
                let bytes = chain::part(conn, part).map_err(|error| chain::sql_error(&error, row.seq))?;
                bytes.filter(|bytes| hash(bytes) == *part).ok_or_else(damaged)?;
                good.insert(*part);
            }
        }
        good.insert(name);
    }
    Ok(())
}
