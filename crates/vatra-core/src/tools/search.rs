use std::{
    io::Read as _,
    path::{Path, PathBuf},
};

use ignore::WalkBuilder;
use serde::Deserialize;
use serde_json::{Value, json};
use vatra_contracts::{Effect, Label, PathClass, Root, Target, ToolOutput, ToolSpec};
use vatra_guard::{StopFlag, classify};

use super::{foreign, parse};
use crate::{
    files::open_nofollow,
    journal::{Intent, Scan, redact},
    tool::{Plan, Tool},
    workspace::Workspace,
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
            name: "search".into(),
            description: "Find lines that contain a text. Ignored files and files with secrets are skipped.".into(),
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
                .map(|secret| {
                    let text = String::from_utf8_lossy(&payload);
                    search(target, &secret, &text, &workspace.stop_flag(), vatra_guard::scan_secrets)
                })
                .map_err(|error| error.to_string()),
            Effect::Search { .. } => Err("the folder changed while Vatra was opening it".to_owned()),
            _ => Err("wrong intent for this tool".to_owned()),
        })
    }
}

fn search(target: &Target, secret: &[(PathBuf, String)], text: &str, stop: &StopFlag, scan: Scan) -> String {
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
        if stop.is_stopped() {
            out.push_str("[Stopped by the user.]\n");
            return out;
        }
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
        // Looking for secrets is the slow part, so only a file that can have a match is checked. The
        // whole file is checked, and the match is looked for again in what is left of it: a match
        // inside a secret, such as the middle of a private key, is never shown.
        let Some(raw) = text_of(entry.path()).filter(|raw| raw.contains(text)) else { continue };
        let content = redact(&raw, scan);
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
        Root::Workspace => Path::new(&target.shown).join(inside),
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
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

#[cfg(test)]
#[allow(clippy::unwrap_used, reason = "a failed step must fail the test")]
mod tests {
    use std::{cell::Cell, fs, ops::Range};

    use super::*;

    fn found(dir: &Path, text: &str, stop: &StopFlag, scan: Scan) -> String {
        let workspace = Workspace::open(dir).unwrap();
        search(&workspace.resolve(".").unwrap(), &[], text, stop, scan)
    }

    #[test]
    fn only_files_that_can_match_are_checked_for_secrets() {
        thread_local!(static CHECKED: Cell<u32> = const { Cell::new(0) });
        fn counting(text: &str) -> Vec<Range<usize>> {
            CHECKED.set(CHECKED.get() + 1);
            vatra_guard::scan_secrets(text)
        }
        let dir = tempfile::tempdir().unwrap();
        for name in ["a", "b", "c"] {
            fs::write(dir.path().join(name), "nothing here").unwrap();
        }
        fs::write(dir.path().join("d"), "the needle").unwrap();
        assert_eq!(found(dir.path(), "needle", &StopFlag::default(), counting), "d:1: the needle\n");
        assert_eq!(CHECKED.get(), 1);
    }

    #[test]
    fn a_match_inside_a_private_key_is_not_shown() {
        // Put together at run time, so that no scanner takes this file for a leak.
        let body = "q7Rk2mXv9TzL4bHn8WcJ3sPdYf6GaE5u".repeat(2);
        let marker = |end: &str| format!("-----{end} PRIVATE{} KEY-----", "");
        let dir = tempfile::tempdir().unwrap();
        let file = format!("{}\n{body}\nMIDDLE{body}\n{body}\n{}\nafter\n", marker("BEGIN"), marker("END"));
        fs::write(dir.path().join("notes.txt"), file).unwrap();
        for part in ["MIDDLE", "q7Rk2mXv", "PRIVATE"] {
            let out = found(dir.path(), part, &StopFlag::default(), vatra_guard::scan_secrets);
            assert_eq!(out, "No matches.", "{part}");
        }
        assert!(found(dir.path(), "after", &StopFlag::default(), vatra_guard::scan_secrets).contains("after"));
    }

    #[test]
    fn a_stopped_search_ends() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("a"), "needle").unwrap();
        let stop = StopFlag::default();
        stop.stop();
        let out = found(dir.path(), "needle", &stop, vatra_guard::scan_secrets);
        assert_eq!(out, "[Stopped by the user.]\n");
    }
}
