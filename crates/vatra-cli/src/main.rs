//! The `vatra` command.
#![forbid(unsafe_code)]

mod render;
mod safe;

use std::{env, process::ExitCode};

use clap::Parser;
use vatra_contracts::{Answer, ApprovalRequest, Approver, Exit, Grade};
use vatra_core::{Agent, Journal, Limits, Tool, Workspace, tools::Read};
use vatra_models::{OpenAiChat, find_local};

use crate::render::{Renderer, complain};

/// An agent that works in the current folder and asks before anything leaves it.
#[derive(Parser)]
#[command(version)]
struct Args {
    /// What to do, for example: vatra "summarize notes.md"
    task: String,
    /// Port of a model engine on this computer. Without it, Vatra looks for one.
    #[arg(long)]
    port: Option<u16>,
}

/// Reading an answer safely needs terminal control, which comes with wave 2. Until then nobody can
/// approve, so the task stops and nothing happens.
struct NobodyThere;

impl Approver for NobodyThere {
    fn ask(&mut self, _request: &ApprovalRequest) -> Answer {
        Answer::Unavailable
    }
}

fn main() -> ExitCode {
    let args = match Args::try_parse() {
        Ok(args) => args,
        Err(error) => {
            let _ = error.print();
            // `clap` would use 2, which means "waiting for approval" here.
            return code(if error.use_stderr() { Exit::Usage } else { Exit::Done });
        }
    };
    code(run(&args).unwrap_or_else(|message| {
        complain(&message);
        Exit::Error
    }))
}

fn code(exit: Exit) -> ExitCode {
    ExitCode::from(exit as u8)
}

fn run(args: &Args) -> Result<Exit, String> {
    let folder = env::current_dir().map_err(|error| error.to_string())?;
    let workspace = Workspace::open(&folder).map_err(|error| error.to_string())?;
    let runtime =
        tokio::runtime::Builder::new_current_thread().enable_all().build().map_err(|error| error.to_string())?;
    runtime.block_on(async {
        let model = match args.port {
            Some(port) => OpenAiChat::local(port).map_err(|error| error.to_string())?,
            None => {
                find_local().await.ok_or("No model is running on this computer. Start llama-server and try again.")?
            }
        };
        let tools: Vec<Box<dyn Tool>> = vec![Box::new(Read)];
        let agent =
            Agent { model: &model, tools: &tools, workspace: &workspace, limits: Limits::default(), grade: Grade::B };
        let mut renderer = Renderer::default();
        let mut journal = Journal::in_memory();
        Ok(agent.run(&args.task, &mut journal, &mut NobodyThere, &mut |event| renderer.show(&event)).await)
    })
}
