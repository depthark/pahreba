//! The commands in the README work as they are written there.
#![allow(clippy::unwrap_used, clippy::panic, reason = "a failed step must fail the test")]

use std::{fs, path::Path, process::Command};

use vatra_evals::fake_server::{FakeServer, Turn};

#[test]
fn the_commands_in_the_readme_work() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let readme = fs::read_to_string(root.join("README.md")).unwrap();
    let commands: Vec<&str> = readme
        .split("```bash\n")
        .skip(1)
        .filter_map(|rest| rest.split("```").next())
        .flat_map(str::lines)
        .filter(|line| line.starts_with("vatra "))
        .collect();
    assert!(commands.iter().any(|line| line.contains("summarize")), "{commands:?}");
    assert!(root.join("crates/vatra-cli/Cargo.toml").exists() && readme.contains("--path crates/vatra-cli"));

    let home = tempfile::tempdir().unwrap();
    let work = tempfile::tempdir().unwrap();
    fs::write(work.path().join("README.md"), "An example.\n").unwrap();
    let server = FakeServer::start(vec![Turn::Say("It is an example.".to_owned())]);
    for line in commands {
        // Every second part stands in quotes. Only the port differs from what a person types.
        let mut args = Vec::new();
        for (index, part) in line.trim_start_matches("vatra ").split('"').enumerate() {
            if index % 2 == 1 { args.push(part) } else { args.extend(part.split_whitespace()) }
        }
        let out = Command::new(env!("CARGO_BIN_EXE_vatra"))
            .args(["--port", &server.port.to_string()])
            .args(args)
            .current_dir(work.path())
            .env("HOME", home.path())
            .env("USERPROFILE", home.path())
            .env("VATRA_LANG", "en")
            .output()
            .unwrap();
        let said = String::from_utf8_lossy(&out.stdout).into_owned() + &String::from_utf8_lossy(&out.stderr);
        // Windows refuses commands, and the checkup says so.
        let known = cfg!(windows) && line.contains("doctor") && said.contains("commands cannot be isolated");
        assert!(out.status.success() || known, "{line}: {said}");
    }
}
