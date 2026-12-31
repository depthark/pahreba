//! Helpers for `evals/perf`. Two things the Python scripts cannot do alone:
//! `serve <turns.json>` starts the scripted model server and prints the time of each request, and
//! `sandbox <folder> <times>` times `true` in the sandbox alone, without snapshot or journal.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, reason = "a measurement helper")]
#![allow(clippy::print_stdout, reason = "the output is read by a script")]

use std::{
    env, fs,
    io::Read as _,
    path::Path,
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use pahreba_contracts::{Effect, Grade, Label, NetRequest};
use pahreba_core::{Workspace, run_environment};
use pahreba_evals::fake_server::{FakeServer, Turn};
use pahreba_guard::{Context, StopFlag, Verdict, decide};
use serde_json::Value;

fn main() -> std::process::ExitCode {
    // The sandbox starts this program again as its helper.
    if let Some(code) = pahreba_sandbox::run_as_helper() {
        return code;
    }
    let args: Vec<String> = env::args().skip(1).collect();
    match args.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
        ["serve", file] => serve(Path::new(file)),
        ["sandbox", folder, times] => sandbox(Path::new(folder), times.parse().expect("a number")),
        _ => panic!("use: perf serve <turns.json> | perf sandbox <folder> <times>"),
    }
    std::process::ExitCode::SUCCESS
}

/// The file holds `[{"tool": "run", "args": {...}}, {"say": "..."}]`. Runs until stdin closes.
fn serve(file: &Path) {
    let turns: Vec<Value> = serde_json::from_slice(&fs::read(file).expect("turns")).expect("JSON");
    let turns = turns
        .into_iter()
        .map(|turn| match turn["say"].as_str() {
            Some(text) => Turn::Say(text.to_owned()),
            None => {
                Turn::Call { tool: turn["tool"].as_str().expect("tool").to_owned().leak(), args: turn["args"].clone() }
            }
        })
        .collect();
    let server = FakeServer::start(turns);
    println!("{}", server.port);
    let requests = server.requests;
    thread::spawn(move || {
        let mut seen = 0;
        loop {
            let now = requests.lock().map_or(seen, |requests| requests.len());
            for _ in seen..now {
                let time = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
                println!("request {}", time.as_secs_f64());
            }
            seen = now;
            thread::sleep(Duration::from_micros(200));
        }
    });
    let _ = std::io::stdin().read_to_end(&mut Vec::new());
}

fn sandbox(folder: &Path, times: u32) {
    let workspace = Workspace::open(folder).expect("folder");
    let scratch = tempfile::tempdir().expect("scratch");
    let system = pahreba_sandbox::system();
    let probe = Instant::now();
    system.probe().expect("isolation");
    println!("probe {}", probe.elapsed().as_secs_f64() * 1000.0);
    for _ in 0..times {
        let cwd = workspace.resolve(".").expect("cwd");
        let effect = Effect::Run { command: "true".to_owned(), cwd, net: NetRequest::Closed, undoable: true };
        let context = Context { label: Label::USER, user_urls: &[], grade: Grade::A };
        let Verdict::Allow(permit) = decide(&context, effect) else { panic!("not allowed") };
        let policy = permit.sandbox_policy(&run_environment(&workspace, scratch.path())).expect("policy");
        let started = Instant::now();
        system.run(&policy, &StopFlag::default(), &mut |_, _| {}).expect("run");
        println!("run {}", started.elapsed().as_secs_f64() * 1000.0);
        thread::sleep(Duration::from_millis(1));
    }
}
