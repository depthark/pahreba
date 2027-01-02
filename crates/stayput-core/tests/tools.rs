//! What read, search, edit and run do and refuse.
#![allow(clippy::unwrap_used, clippy::panic, clippy::expect_used, reason = "a failed step must fail the test")]

mod common;

use std::fs;

use common::*;
use serde_json::{Value, json};
use stayput_contracts::{Effect, Grade, Label, NetRequest, ToolOutput};
use stayput_core::{
    Journal, Tool, Workspace,
    tools::{Edit, Read, Search},
};
use stayput_guard::{Context, Verdict, decide};

/// Plan, Guard, journal and execute, with a step in between that changes the files.
fn act_between(
    tool: &dyn Tool,
    args: Value,
    workspace: &Workspace,
    between: impl FnOnce(),
) -> Result<ToolOutput, String> {
    let plan = tool.plan(args, workspace)?;
    let context = Context { label: Label::USER, user_urls: &[], grade: Grade::A };
    let permit = match decide(&context, plan.effect) {
        Verdict::Allow(permit) => permit,
        Verdict::Deny { reason, .. } => return Err(reason.to_string()),
        Verdict::Ask(pending) => return Err(format!("{:?}", pending.request().reason)),
    };
    let intent = Journal::in_memory().begin("1", permit, Label::USER).unwrap();
    between();
    let output = tool.execute(intent, plan.payload, workspace);
    if output.is_error { Err(output.text) } else { Ok(output) }
}

fn act(tool: &dyn Tool, args: Value, workspace: &Workspace) -> Result<String, String> {
    act_between(tool, args, workspace, || {}).map(|output| output.text)
}

/// The hash from the first line of a read.
fn hash_of(workspace: &Workspace, path: &str) -> String {
    let text = act(&Read, json!({ "path": path }), workspace).unwrap();
    text.split_once("[hash ").unwrap().1[..16].to_owned()
}

fn change(workspace: &Workspace, path: &str, old: &str, new: &str) -> Result<String, String> {
    let hash = hash_of(workspace, path);
    act(&Edit, json!({ "path": path, "hash": hash, "old": old, "new": new }), workspace)
}

#[test]
fn edit_replaces_exactly_one_occurrence_and_keeps_crlf_and_bom() {
    let (dir, ws) = folder(&[("a.txt", "\u{feff}one\r\ntwo\r\ntwo\r\n"), ("b", "aaa")]);
    change(&ws, "a.txt", "one\ntwo\n", "1\n2\n").unwrap();
    assert_eq!(fs::read_to_string(dir.path().join("a.txt")).unwrap(), "\u{feff}1\r\n2\r\ntwo\r\n");
    change(&ws, "a.txt", "\n2\n", "\n3\n").unwrap();
    assert!(change(&ws, "a.txt", "nothing", "x").unwrap_err().contains("does not occur"));
    change(&ws, "a.txt", "two", "x\ny").unwrap();
    assert_eq!(fs::read_to_string(dir.path().join("a.txt")).unwrap(), "\u{feff}1\r\n3\r\nx\r\ny\r\n");
    // Overlapping occurrences count as two.
    assert!(change(&ws, "b", "aa", "x").unwrap_err().contains("more than once"));
}

#[cfg(unix)]
#[test]
fn edit_keeps_the_mode_and_leaves_no_temporary_file() {
    use std::os::unix::fs::PermissionsExt as _;
    let (dir, ws) = folder(&[("tool.sh", "echo a\n")]);
    fs::set_permissions(dir.path().join("tool.sh"), fs::Permissions::from_mode(0o750)).unwrap();
    change(&ws, "tool.sh", "a", "b").unwrap();
    assert_eq!(fs::metadata(dir.path().join("tool.sh")).unwrap().permissions().mode() & 0o777, 0o750);
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
}

#[test]
fn edit_needs_the_current_hash_and_creates_only_missing_files() {
    let (dir, ws) = folder(&[("a.txt", "one")]);
    let hash = hash_of(&ws, "a.txt");
    fs::write(dir.path().join("a.txt"), "one, changed").unwrap();
    let stale = act(&Edit, json!({ "path": "a.txt", "hash": hash, "old": "one", "new": "x" }), &ws);
    assert!(stale.unwrap_err().contains("changed since"));
    assert!(act(&Edit, json!({ "path": "a.txt", "new": "x" }), &ws).unwrap_err().contains("exists"));

    act(&Edit, json!({ "path": "new/deep/b.txt", "new": "b\n" }), &ws).unwrap();
    assert_eq!(fs::read_to_string(dir.path().join("new/deep/b.txt")).unwrap(), "b\n");

    // A file that appeared after the check is not overwritten.
    let between = || fs::write(dir.path().join("c"), "mine").unwrap();
    assert!(act_between(&Edit, json!({ "path": "c", "new": "x" }), &ws, between).is_err());
    assert_eq!(fs::read_to_string(dir.path().join("c")).unwrap(), "mine");
}

#[test]
fn edit_does_not_write_over_a_file_that_changed_after_the_check() {
    let (dir, ws) = folder(&[("a.txt", "one")]);
    let hash = hash_of(&ws, "a.txt");
    let between = || fs::write(dir.path().join("a.txt"), "the user typed").unwrap();
    let args = json!({ "path": "a.txt", "hash": hash, "old": "one", "new": "x" });
    assert!(act_between(&Edit, args, &ws, between).is_err());
    assert_eq!(fs::read_to_string(dir.path().join("a.txt")).unwrap(), "the user typed");
}

#[cfg(unix)]
#[test]
fn edit_refuses_symbolic_and_hard_links() {
    let (dir, ws) = folder(&[("real", "text"), ("other", "text")]);
    std::os::unix::fs::symlink("real", dir.path().join("soft")).unwrap();
    fs::hard_link(dir.path().join("other"), dir.path().join("hard")).unwrap();
    let hash = hash_of(&ws, "real");
    let soft = act(&Edit, json!({ "path": "soft", "hash": hash, "old": "text", "new": "x" }), &ws);
    assert!(soft.unwrap_err().contains("symbolic link"));
    let hard = act(&Edit, json!({ "path": "hard", "hash": hash, "old": "text", "new": "x" }), &ws);
    assert!(hard.unwrap_err().contains("hard link"));
}

#[cfg(unix)]
#[test]
fn a_link_swapped_in_after_the_check_is_not_followed() {
    let outside = tempfile::tempdir().unwrap();
    fs::write(outside.path().join("a.txt"), "invented outside text").unwrap();
    let swap_file = |dir: &std::path::Path| {
        fs::remove_file(dir.join("sub/a.txt")).unwrap();
        std::os::unix::fs::symlink(outside.path().join("a.txt"), dir.join("sub/a.txt")).unwrap();
    };
    let swap_folder = |dir: &std::path::Path| {
        fs::rename(dir.join("sub"), dir.join("was")).unwrap();
        std::os::unix::fs::symlink(outside.path(), dir.join("sub")).unwrap();
    };
    let swaps: [&dyn Fn(&std::path::Path); 2] = [&swap_file, &swap_folder];
    for swap in swaps {
        let (dir, ws) = folder(&[("sub/a.txt", "inside")]);
        let got = act_between(&Read, json!({ "path": "sub/a.txt" }), &ws, || swap(dir.path()));
        assert!(!got.unwrap_err().contains("invented"));

        let (dir, ws) = folder(&[("sub/a.txt", "inside")]);
        let hash = hash_of(&ws, "sub/a.txt");
        let args = json!({ "path": "sub/a.txt", "hash": hash, "old": "inside", "new": "x" });
        assert!(act_between(&Edit, args, &ws, || swap(dir.path())).is_err());
        assert_eq!(fs::read_to_string(outside.path().join("a.txt")).unwrap(), "invented outside text");
    }
}

#[test]
fn search_skips_ignored_secret_and_control_files() {
    let (dir, ws) = folder(&[
        ("src/a.rs", "needle one"),
        (".gitignore", "target/\n"),
        ("target/b", "needle ignored"),
        (".env", "needle secret"),
        ("keys/server.pem", "needle secret"),
        (".git/config", "needle control"),
        (".github/ci.yml", "needle two"),
    ]);
    // A second name of a secret file must not open a way to it.
    fs::hard_link(dir.path().join(".env"), dir.path().join("innocent.txt")).unwrap();
    let text = act(&Search, json!({ "text": "needle" }), &ws).unwrap();
    assert_eq!(text, ".github/ci.yml:1: needle two\nsrc/a.rs:1: needle one\n");
    assert_eq!(act(&Search, json!({ "text": "needle", "path": "src" }), &ws).unwrap(), "src/a.rs:1: needle one\n");
}

#[test]
fn arguments_are_strict() {
    let (_dir, ws) = folder(&[("a", "a")]);
    let tools = no_commands(&ws);
    for tool in &tools {
        let spec = tool.spec();
        assert_eq!(spec.schema["additionalProperties"], json!(false), "{}", spec.name);
        for args in [json!({}), json!({ "path": "a", "text": "a", "command": "a", "new": "a", "extra": 1 })] {
            assert!(tool.plan(args, &ws).is_err(), "{}", spec.name);
        }
    }
    let run = tools.iter().find(|tool| tool.spec().name == "run").unwrap();
    assert!(run.plan(json!({ "command": 1 }), &ws).is_err());
    assert!(run.plan(json!({ "command": " " }), &ws).is_err());
    assert!(run.plan(json!({ "command": "ls", "hosts": "a.example" }), &ws).is_err());
    let plan = run.plan(json!({ "command": "ls", "hosts": ["a.example"] }), &ws).unwrap();
    assert!(matches!(plan.effect, Effect::Run { net: NetRequest::Hosts(_), undoable: true, .. }));
}

#[test]
fn long_output_keeps_head_and_tail() {
    let (_dir, ws) = folder(&[]);
    let tools = tools(&ws, |_, _| (1, format!("FIRST {} LAST", "x".repeat(100_000))));
    let model = FakeModel::turns(vec![vec![call("run", json!({ "command": "noisy" }))]]);
    Setup::new(&model, &tools, &ws).run("go", &mut Journal::in_memory());
    let (content, is_error) = last_result(&model.seen.borrow()[1]).unwrap();
    assert!(is_error && content.len() <= 8 * 1024 + 100, "{}", content.len());
    assert!(content.contains("Exit code 1.") && content.contains("FIRST") && content.ends_with("LAST"));
    assert!(content.contains("left out"));
}

#[test]
fn edit_does_not_open_a_secret_file_before_the_guard_speaks() {
    let (_dir, ws) = folder(&[(".env", "invented")]);
    for old in ["invented", "something else"] {
        let args = json!({ "path": ".env", "hash": "0000000000000000", "old": old, "new": "x" });
        assert_eq!(act(&Edit, args, &ws).unwrap_err(), "the file may contain secrets");
    }
}
