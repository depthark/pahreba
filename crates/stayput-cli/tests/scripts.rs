//! The examples in docs/scripts.md work as they are written there.
#![cfg(unix)]
#![allow(clippy::unwrap_used, clippy::panic, reason = "a failed step must fail the test")]

use std::{
    collections::BTreeMap,
    fs,
    os::unix::fs::PermissionsExt,
    path::Path,
    process::{Command, Stdio},
    sync::mpsc,
    time::Duration,
};

use serde_json::Value;
use stayput_evals::fake_server::{FakeServer, Turn};

struct Shell {
    home: tempfile::TempDir,
    root: tempfile::TempDir,
    path: String,
}

impl Shell {
    fn run(&self, folder: &Path, script: &str) -> (bool, String, String) {
        let mut command = Command::new("/bin/sh");
        command.args(["-e", "-c", script]).current_dir(folder).env_clear().stdin(Stdio::null());
        command.env("PATH", &self.path).env("HOME", self.home.path()).env("STAYPUT_LANG", "en");
        let (done, wait) = mpsc::channel();
        std::thread::spawn(move || done.send(command.output().unwrap()));
        let out = wait.recv_timeout(Duration::from_secs(60)).unwrap_or_else(|_| panic!("does not end: {script}"));
        let text = |bytes| String::from_utf8(bytes).unwrap();
        (out.status.success(), text(out.stdout), text(out.stderr))
    }
}

/// Ends every session, also of a failed test.
impl Drop for Shell {
    fn drop(&mut self) {
        self.run(self.root.path(), "stayput stop");
    }
}

fn blocks<'a>(page: &'a str, kind: &str) -> Vec<(usize, &'a str)> {
    let fence = format!("```{kind}\n");
    page.match_indices(&fence).map(|(at, _)| (at, page[at + fence.len()..].split("```").next().unwrap())).collect()
}

/// Each line's type and the names of its fields.
fn shape(text: &str) -> Vec<(String, Vec<String>)> {
    text.lines()
        .map(|line| {
            let value: BTreeMap<String, Value> = serde_json::from_str(line).unwrap();
            (value["type"].as_str().unwrap().to_owned(), value.into_keys().collect())
        })
        .collect()
}

#[test]
fn the_examples_about_scripts_work() {
    let page = fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/scripts.md")).unwrap();
    let server = FakeServer::start(vec![
        Turn::Say("The notes are short.\n".into()),
        Turn::Say("Short.\n".into()),
        Turn::Say("Checked.\n".into()),
        Turn::Say("There are three files.\n".into()),
    ]);
    let root = tempfile::tempdir().unwrap();
    let bin = root.path().join("bin");
    fs::create_dir(&bin).unwrap();
    let wrapper = format!("#!/bin/sh\nexec '{}' --port {} \"$@\"\n", env!("CARGO_BIN_EXE_stayput"), server.port);
    fs::write(bin.join("stayput"), wrapper).unwrap();
    fs::set_permissions(bin.join("stayput"), fs::Permissions::from_mode(0o755)).unwrap();
    let path = format!("{}:{}", bin.display(), std::env::var("PATH").unwrap());
    let shell = Shell { home: tempfile::tempdir().unwrap(), root, path };

    let project = shell.root.path().join("project");
    fs::create_dir(&project).unwrap();
    fs::write(project.join("notes.md"), "Some notes.\n").unwrap();
    let git = "git init -q . && git add notes.md && git -c user.name=T -c user.email=t@example.invalid \
               -c commit.gpgsign=false commit -qm first";
    assert!(shell.run(&project, git).0);

    let examples = blocks(&page, "sh");
    let shown = blocks(&page, "json");
    assert!(examples.len() >= 5 && shown.len() == 1, "{} {}", examples.len(), shown.len());
    for (index, (at, script)) in examples.iter().enumerate() {
        let (ok, out, err) = shell.run(&project, script);
        assert!(ok, "{script}: {out} {err}");
        // The JSON on the page is what the example above it prints.
        let next = examples.get(index + 1).map_or(page.len(), |next| next.0);
        for (_, json) in shown.iter().filter(|(place, _)| place > at && *place < next) {
            assert_eq!(shape(&out), shape(json), "{out}");
        }
    }
}
