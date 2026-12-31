//! The measurable targets of the brief that do not need a person.

use std::{
    fmt::Write as _,
    fs,
    path::Path,
    process::{Command, Stdio},
    time::Instant,
};

use pahreba_contracts::{Effect, Grade, Label};
use pahreba_core::Workspace;
use pahreba_guard::{Context, decide};
use serde::Serialize;
use serde_json::json;

use crate::fake_server::{FakeServer, Turn};

#[derive(Debug, Serialize)]
pub struct Measure {
    pub name: &'static str,
    /// `None` when it could not be measured; that fails too.
    pub value: Option<f64>,
    pub target: f64,
    pub unit: &'static str,
    pub note: String,
}

impl Measure {
    #[must_use]
    pub fn passed(&self) -> bool {
        self.value.is_some_and(|value| value < self.target)
    }
}

#[must_use]
pub fn render(measures: &[Measure]) -> String {
    let mut out = String::new();
    for measure in measures {
        let value = measure.value.map_or_else(|| "not measured".to_owned(), |value| format!("{value:.3}"));
        let _ = writeln!(
            out,
            "{} {}: {value} {} (target under {}) {}",
            if measure.passed() { "ok  " } else { "FAIL" },
            measure.name,
            measure.unit,
            measure.target,
            measure.note
        );
    }
    out
}

fn measure(name: &'static str, target: f64, unit: &'static str, result: Result<f64, String>) -> Measure {
    let (value, note) = match result {
        Ok(value) => (Some(value), String::new()),
        Err(error) => (None, error),
    };
    Measure { name, value, target, unit, note }
}

#[must_use]
pub fn run(pahreba: &Path) -> Vec<Measure> {
    let size = fs::metadata(pahreba).map(|meta| meta.len() as f64 / 1e6).map_err(|error| error.to_string());
    vec![
        measure("Guard decision with path resolution, p95", 5.0, "ms", guard_p95()),
        measure("pahreba --version, median", 50.0, "ms", start_time(pahreba)),
        measure("size of pahreba", 40.0, "MB", size),
        measure("peak memory of a scripted task", 60.0, "MB", peak_memory(pahreba)),
    ]
}

fn guard_p95() -> Result<f64, String> {
    let folder = tempfile::tempdir().map_err(|error| error.to_string())?;
    let deep = folder.path().join("a/b/c/d/e");
    fs::create_dir_all(&deep).map_err(|error| error.to_string())?;
    fs::write(deep.join("file.rs"), "x").map_err(|error| error.to_string())?;
    let workspace = Workspace::open(folder.path()).map_err(|error| error.to_string())?;
    let mut times = Vec::new();
    for _ in 0..10_000 {
        let started = Instant::now();
        let target = workspace.resolve("a/b/c/d/e/file.rs").map_err(|error| error.to_string())?;
        let context = Context { label: Label::FOREIGN, user_urls: &[], grade: Grade::A };
        let verdict = decide(&context, Effect::Read { target });
        times.push(started.elapsed().as_secs_f64() * 1000.0);
        drop(std::hint::black_box(verdict));
    }
    times.sort_by(f64::total_cmp);
    Ok(times[times.len() * 95 / 100])
}

fn start_time(pahreba: &Path) -> Result<f64, String> {
    let mut times = Vec::new();
    for _ in 0..21 {
        let started = Instant::now();
        let status = Command::new(pahreba)
            .arg("--version")
            .stdout(Stdio::null())
            .status()
            .map_err(|error| format!("{}: {error}", pahreba.display()))?;
        if !status.success() {
            return Err(format!("{status}"));
        }
        times.push(started.elapsed().as_secs_f64() * 1000.0);
    }
    times.sort_by(f64::total_cmp);
    Ok(times[times.len() / 2])
}

/// Asks the system's `time` program; measuring a child ourselves would need `unsafe`.
fn peak_memory(pahreba: &Path) -> Result<f64, String> {
    // macOS prints bytes, GNU time prints kilobytes.
    let (flag, label, per_megabyte) = if cfg!(target_os = "macos") {
        ("-l", "maximum resident set size", 1e6)
    } else if cfg!(target_os = "linux") {
        ("-v", "Maximum resident set size (kbytes):", 1e3)
    } else {
        return Err("no way to measure on this system yet".to_owned());
    };
    let folder = tempfile::tempdir().map_err(|error| error.to_string())?;
    fs::write(folder.path().join("big.txt"), "line of text\n".repeat(4000)).map_err(|error| error.to_string())?;
    // Pahreba keeps its journal in the home folder; measuring must not touch the real one.
    let home = tempfile::tempdir().map_err(|error| error.to_string())?;
    // Another part each time, because the same call over and over ends a task.
    let read = |part: u32| Turn::Call {
        tool: "read",
        args: json!({ "path": "big.txt", "offset": 1 + part * 300, "limit": 100 }),
    };
    let server = FakeServer::start((0..10).map(read).collect());
    let output = Command::new("/usr/bin/time")
        .arg(flag)
        .arg(pahreba)
        .args(["--port", &server.port.to_string(), "summarize big.txt"])
        .current_dir(folder.path())
        .env("HOME", home.path())
        .env("PAHREBA_LANG", "en")
        .stdin(Stdio::null())
        .output()
        .map_err(|error| format!("/usr/bin/time: {error}"))?;
    let report = String::from_utf8_lossy(&output.stderr);
    if !output.status.success() {
        let said = report.lines().find(|line| line.starts_with("Error:")).unwrap_or_default();
        return Err(format!("the task failed: {} {said}", output.status));
    }
    let line = report.lines().find(|line| line.contains(label)).ok_or("no memory figure")?;
    let number: String = line.replace(label, "").chars().filter(char::is_ascii_digit).collect();
    number.parse::<f64>().map(|value| value / per_megabyte).map_err(|error| error.to_string())
}
