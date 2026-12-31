use std::{fs, io::Read as _, path::Path};

use pahreba_contracts::{Effect, Hash, Label, PathClass, Preview, Root, Target, ToolOutput, ToolSpec};
use pahreba_guard::classify;
use serde::Deserialize;
use serde_json::{Value, json};

use super::{parse, read::MAX_BYTES};
use crate::{
    files::{NEW_FILE, NEW_FOLDER, hash, hex, mode_of, sync_folder, write_new},
    journal::Intent,
    tool::{Plan, Tool},
    workspace::Workspace,
};

const BOM: &str = "\u{feff}";

/// Replaces one piece of a file, or creates a file.
#[derive(Debug, Default)]
pub struct Edit;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Args {
    path: String,
    hash: Option<String>,
    old: Option<String>,
    new: String,
}

/// Name of the file that is written before the rename. Recovery removes it after a crash.
pub(crate) fn temporary_name(seq: u64) -> String {
    format!(".pahreba-edit-{seq}.tmp")
}

impl Tool for Edit {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "edit".into(),
            description: "Change a file: give a text that occurs exactly once and its replacement. To create a \
                          file, give only path and new."
                .into(),
            schema: json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string" },
                    "hash": { "type": "string", "description": "Hash from the first line of read, to be sure that the file is still the same" },
                    "old": { "type": "string", "description": "Text to replace" },
                    "new": { "type": "string", "description": "Replacement, or content of a new file" }
                },
                "required": ["path", "new"],
                "additionalProperties": false
            }),
        }
    }

    fn spec_label(&self) -> Label {
        Label::EMPTY
    }

    fn plan(&self, args: Value, workspace: &Workspace) -> Result<Plan, String> {
        let args: Args = parse(args)?;
        let path = &args.path;
        let is_link = fs::symlink_metadata(workspace.root().join(path)).is_ok_and(|meta| meta.is_symlink());
        if is_link {
            return Err(format!("{path}: is a symbolic link; edit the file it points to"));
        }
        let target = workspace.resolve_new(path).map_err(|error| format!("{path}: {error}"))?;
        // Such a file is not opened at all: an error about its content would tell the model something
        // before the Guard has spoken. The Guard says why it is refused.
        let secret = |name: &str| classify(name) == PathClass::Secret;
        let closed = target.root == Root::Outside
            || target.links > 1
            || target.asked.as_deref().is_some_and(secret)
            || secret(&target.shown);
        let (before, content, removed, added) = match (&args.old, &args.hash, target.links) {
            _ if closed => (None, String::new(), 0, 0),
            (None, None, 0) => (None, args.new.clone(), 0, args.new.lines().count()),
            (Some(old), expected, 1..) => {
                let bytes = current(workspace, &target)?;
                let digest = hash(&bytes);
                let same = |hash: &String| hash.len() >= 16 && hex(&digest).starts_with(&hash.to_lowercase());
                if !expected.as_ref().is_none_or(same) {
                    return Err(format!("{path}: the file changed since it was read; read it again"));
                }
                let content = replace(bytes, old, &args.new)?;
                (Some(digest), content, old.lines().count(), args.new.lines().count())
            }
            (_, _, 0) => return Err(format!("{path}: there is no such file; to create it give only path and new")),
            _ => return Err(format!("{path}: the file exists; give old")),
        };
        let payload = content.into_bytes();
        let effect =
            Effect::Edit { target, before, after: hash(&payload), added: count(added), removed: count(removed) };
        let preview = Preview { removed: args.old.unwrap_or_default(), added: args.new };
        Ok(Plan { effect, payload, preview })
    }

    fn execute(&self, intent: Intent, payload: Vec<u8>, workspace: &Workspace) -> ToolOutput {
        let result = match intent.effect() {
            Effect::Edit { target, before, after, .. } if hash(&payload) == *after => {
                apply(workspace, target, *before, &payload, intent.seq())
            }
            _ => Err("wrong intent for this tool".to_owned()),
        };
        match result {
            // No outside bytes: the model wrote this content itself.
            Ok(()) => ToolOutput {
                text: format!("Saved. New hash {}.", hex(&hash(&payload)).get(..16).unwrap_or_default()),
                is_error: false,
                label: Label { integrity: pahreba_contracts::Integrity::Tool, ..Label::FOREIGN },
            },
            Err(error) => super::foreign(Err(error)),
        }
    }
}

fn count(lines: usize) -> u32 {
    u32::try_from(lines).unwrap_or(u32::MAX)
}

fn current(workspace: &Workspace, target: &Target) -> Result<Vec<u8>, String> {
    let file = workspace.open_checked(target)?;
    let mut bytes = Vec::new();
    file.take(MAX_BYTES + 1).read_to_end(&mut bytes).map_err(|error| error.to_string())?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err("the file is too large to edit".to_owned());
    }
    Ok(bytes)
}

/// Exactly one occurrence. A file with CRLF lines stays one, and a byte order mark stays.
fn replace(bytes: Vec<u8>, old: &str, new: &str) -> Result<String, String> {
    let text = String::from_utf8(bytes).map_err(|_| "the file is not UTF-8 text".to_owned())?;
    let (bom, body) = match text.strip_prefix(BOM) {
        Some(body) => (BOM, body),
        None => ("", text.as_str()),
    };
    let crlf = body.contains("\r\n");
    let fit = |part: &str| {
        if crlf { part.replace("\r\n", "\n").replace('\n', "\r\n") } else { part.to_owned() }
    };
    let (old, new) = (fit(old), fit(new));
    if old.is_empty() {
        return Err("old must not be empty".to_owned());
    }
    let first = body.find(&old).ok_or("old does not occur in the file")?;
    // Searched from the next character, so that overlapping occurrences count too.
    let step = body.get(first..).and_then(|rest| rest.chars().next()).map_or(1, char::len_utf8);
    if body.get(first + step..).is_some_and(|rest| rest.contains(&old)) {
        return Err("old occurs more than once; give more of the surrounding text".to_owned());
    }
    Ok(format!("{bom}{}", body.replacen(&old, &new, 1)))
}

/// Writes next to the file and renames over it, so that the file is never half written.
fn apply(workspace: &Workspace, target: &Target, before: Option<Hash>, payload: &[u8], seq: u64) -> Result<(), String> {
    let changed = || "the file changed since it was checked; nothing was written".to_owned();
    let io = |error: std::io::Error| error.to_string();
    if target.root != Root::Workspace || !workspace.unchanged(target) {
        return Err(changed());
    }
    let parent = target.path.parent().ok_or_else(changed)?;
    let mode = match before {
        Some(expected) => {
            if target.links > 1 || hash(&current(workspace, target)?) != expected {
                return Err(changed());
            }
            mode_of(&fs::symlink_metadata(&target.path).map_err(io)?)
        }
        None => {
            create_folders(workspace.root(), parent)?;
            NEW_FILE
        }
    };
    let temporary = parent.join(temporary_name(seq));
    write_new(&temporary, payload, mode).map_err(io)?;
    let placed = match before {
        // A hard link fails when somebody created the file meanwhile; a rename would replace it.
        None => fs::hard_link(&temporary, &target.path).and_then(|()| fs::remove_file(&temporary)),
        Some(_) => fs::rename(&temporary, &target.path),
    };
    if let Err(error) = placed {
        let _ = fs::remove_file(&temporary);
        return Err(io(error));
    }
    sync_folder(parent).map_err(io)
}

/// Creates the missing folders one by one and never walks through a link.
fn create_folders(root: &Path, folder: &Path) -> Result<(), String> {
    let inside = folder.strip_prefix(root).map_err(|_| "outside the workspace".to_owned())?;
    let mut path = root.to_path_buf();
    for part in inside {
        path.push(part);
        match fs::symlink_metadata(&path) {
            Ok(meta) if meta.is_dir() => {}
            Ok(_) => return Err("a part of the path is not a folder".to_owned()),
            Err(_) => fs::create_dir(&path)
                .and_then(|()| crate::files::set_mode(&path, NEW_FOLDER))
                .map_err(|error| error.to_string())?,
        }
    }
    Ok(())
}
