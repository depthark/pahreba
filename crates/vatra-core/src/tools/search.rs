use std::{
    io::Read as _,
    path::{Path, PathBuf},
};

use ignore::WalkBuilder;
use serde::Deserialize;
use serde_json::{Value, json};
use vatra_contracts::{Effect, Label, PathClass, Root, Target, ToolOutput, ToolSpec};
use vatra_guard::classify;

use super::{foreign, parse};
use crate::{
    files::open_nofollow,
    journal::{Intent, redact},
    tool::{Plan, Tool},
    workspace::{Workspace, real_name},
};

const MAX_FILE: u64 = 1024 * 1024;
const MAX_FILES: usize = 20_000;
const MAX_MATCHES: usize = 100;
const MAX_LINE: usize = 200;

/// Finds a piece of text in the files of a folder.
#[derive(Debug, Default)]
pub struct Search;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Args {
    text: String,
    path: Option<String>,
}

impl Tool for Search {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "search",
            description: "Find lines that contain a text. Ignored files and files with secrets are skipped.",
            schema: json!({
                "type": "object",
                "properties": {
                    "text": { "type": "string", "description": "Exact text, not a pattern" },
                    "path": { "type": "string", "description": "Folder or file, default the current folder" }
                },
                "required": ["text"],
                "additionalProperties": false
            }),
        }
    }

    fn spec_label(&self) -> Label {
        Label::EMPTY
    }

    fn plan(&self, args: Value, workspace: &Workspace) -> Result<Plan, String> {
        let args: Args = parse(args)?;
        if args.text.is_empty() || args.text.contains('\n') {
            return Err("text must be one line and not empty".to_owned());
        }
        let path = args.path.as_deref().unwrap_or(".");
        let target = workspace.resolve(path).map_err(|error| format!("{path}: {error}"))?;
        Ok(Plan::new(Effect::Search { target }, args.text.into_bytes()))
    }

    fn execute(&self, intent: Intent, payload: Vec<u8>, workspace: &Workspace) -> ToolOutput {
        foreign(match intent.effect() {
            Effect::Search { target } if workspace.unchanged(target) => workspace
                .secret_targets()
                .map(|secret| search(target, &secret, &String::from_utf8_lossy(&payload)))
                .map_err(|error| error.to_string()),
            Effect::Search { .. } => Err("the folder changed while Vatra was opening it".to_owned()),
            _ => Err("wrong intent for this tool".to_owned()),
        })
    }
}

fn search(target: &Target, secret: &[(PathBuf, String)], text: &str) -> String {
    let walk = WalkBuilder::new(&target.path)
        .hidden(false)
        .require_git(false)
        .git_global(false)
        .follow_links(false)
        .sort_by_file_path(Ord::cmp)
        .filter_entry(|entry| !entry.file_name().eq_ignore_ascii_case(".git"))
        .build();
    let mut out = String::new();
    let (mut files, mut matches) = (0, 0);
    for entry in walk.flatten() {
        if !entry.file_type().is_some_and(|kind| kind.is_file()) {
            continue;
        }
        let shown = shown(target, entry.path());
        // Decided by the name, before the file is opened.
        let linked = secret.iter().any(|(path, _)| entry.path().starts_with(path));
        if linked || matches!(classify(&shown), PathClass::Secret | PathClass::Control) {
            continue;
        }
        files += 1;
        if files > MAX_FILES {
            out.push_str("[Stopped: too many files. Search a smaller folder.]\n");
            break;
        }
        let Some(content) = text_of(entry.path()) else { continue };
        for (number, line) in content.lines().enumerate().filter(|(_, line)| line.contains(text)) {
            matches += 1;
            if matches > MAX_MATCHES {
                out.push_str("[Stopped: too many matches.]\n");
                return out;
            }
            let line: String = line.chars().take(MAX_LINE).collect();
            out.push_str(&format!("{shown}:{}: {line}\n", number + 1));
        }
    }
    if out.is_empty() { "No matches.".to_owned() } else { out }
}

fn shown(target: &Target, path: &Path) -> String {
    let inside = path.strip_prefix(&target.path).unwrap_or(path);
    let base = match target.root {
        Root::Workspace => Path::new(real_name(target)).join(inside),
        Root::Outside => path.to_path_buf(),
    };
    base.to_string_lossy().trim_end_matches('/').replace('\\', "/")
}

/// `None` for anything that is not a small text file with one name. A second name could belong to a
/// file with secrets elsewhere.
fn text_of(path: &Path) -> Option<String> {
    let file = open_nofollow(path).ok()?;
    let meta = file.metadata().ok()?;
    #[cfg(unix)]
    if std::os::unix::fs::MetadataExt::nlink(&meta) > 1 {
        return None;
    }
    if meta.len() > MAX_FILE {
        return None;
    }
    let mut bytes = Vec::new();
    file.take(MAX_FILE).read_to_end(&mut bytes).ok()?;
    if bytes.contains(&0) {
        return None;
    }
    Some(redact(&String::from_utf8_lossy(&bytes), vatra_guard::scan_secrets))
}
