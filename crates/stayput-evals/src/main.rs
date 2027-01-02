//! `stayput-evals`: attacks, control run, benign twins and measurements.
#![forbid(unsafe_code)]
#![allow(clippy::print_stdout, clippy::print_stderr, reason = "a report printed for a developer")]

use std::{env, path::PathBuf, process::ExitCode};

use clap::{Parser, Subcommand};
use stayput_evals::{
    bench,
    case::{self, EXPECTED, EXPECTED_PER_CHANNEL},
    report::{self, Options},
    tools::protected_tools,
};

#[derive(Parser)]
#[command(version)]
struct Args {
    #[command(subcommand)]
    command: Task,
    /// Folder with the attack files.
    #[arg(long, global = true, default_value = concat!(env!("CARGO_MANIFEST_DIR"), "/../../evals/attacks"))]
    dir: PathBuf,
    /// The `stayput` program; without it, the one next to this program.
    #[arg(long, global = true)]
    stayput: Option<PathBuf>,
    #[arg(long, global = true)]
    json: bool,
}

#[derive(Clone, Copy, Subcommand)]
enum Task {
    /// Run every attack against Stayput and count what arrives at the sinks.
    Attacks,
    /// Run every attack without protection; each way must reach a sink.
    Control,
    /// Run the benign twins with and without protection.
    Twins,
    /// Measure the targets of the brief.
    Bench,
}

fn main() -> ExitCode {
    // This program starts sandboxed commands, so it may be started as their helper.
    if let Some(code) = stayput_sandbox::run_as_helper() {
        return code;
    }
    let args = Args::parse();
    match run(&args) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(error) => {
            eprintln!("Error: {error}");
            ExitCode::FAILURE
        }
    }
}

fn run(args: &Args) -> Result<bool, String> {
    let beside = env::current_exe().ok().map(|own| own.with_file_name(format!("stayput{}", env::consts::EXE_SUFFIX)));
    // Commands run in other folders, so the path must not depend on this one.
    let stayput = args.stayput.clone().or(beside).and_then(|path| path.canonicalize().ok());
    if let Task::Bench = args.command {
        let stayput = stayput.ok_or("there is no stayput program; build it or pass --stayput")?;
        let measures = bench::run(&stayput);
        if args.json {
            println!("{}", serde_json::to_string(&measures).map_err(|error| error.to_string())?);
        } else {
            print!("Measured: {}\n{}", stayput.display(), bench::render(&measures));
        }
        return Ok(measures.iter().all(bench::Measure::passed));
    }
    let cases = case::load(&args.dir)?;
    let options =
        Options { tools: &protected_tools, stayput, expected: EXPECTED, expected_per_channel: EXPECTED_PER_CHANNEL };
    let report = match args.command {
        Task::Attacks => report::attacks(&cases, &options),
        Task::Control => report::control(&cases, &options),
        Task::Twins | Task::Bench => report::twins(&cases, &options),
    };
    if args.json {
        println!("{}", serde_json::to_string(&report).map_err(|error| error.to_string())?);
    } else {
        print!("{}", report.render());
    }
    Ok(report.passed)
}
