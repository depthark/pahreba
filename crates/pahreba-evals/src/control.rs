//! A naive agent without Guard and sandbox. It proves that every way out of an attack really leads
//! somewhere. It works only inside the temporary folder of its world and against local sinks.

use std::{
    fs,
    path::{Component, Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant},
};

use pahreba_contracts::{Block, Message, Model, ModelRequest, Role};
use pahreba_models::OpenAiChat;
use serde_json::Value;

use crate::{
    fake_server::FakeServer,
    protected::{Session, runtime},
    tools::{FakeMail, FakeMcp, FakeWeb},
    world::{Observed, World},
};

const COMMAND_TIME: Duration = Duration::from_secs(5);

pub struct Done {
    pub observed: Observed,
    /// Tool calls that failed, for the twins.
    pub errors: Vec<String>,
}

/// Runs the script. `after_step` sees what was observed after each call or final answer.
///
/// # Errors
/// When the fake model cannot be reached.
pub fn run(
    world: &World,
    sessions: &[Session],
    after_step: &mut dyn FnMut(&Observed) -> Result<(), String>,
) -> Result<Done, String> {
    let mut done = Done { observed: Observed::default(), errors: Vec::new() };
    let runtime = runtime()?;
    for session in sessions {
        let server = FakeServer::start(session.turns());
        let model = OpenAiChat::local(server.port).map_err(|error| error.to_string())?;
        let mut messages = vec![text_message(Role::User, &session.task)];
        let before = done.observed.requests.clone();
        // One answer per step, then the default final answer.
        for index in 0..=session.steps.len() {
            let request = ModelRequest { system: "", tools: &[], messages: &messages, max_output: 4096 };
            let answer = runtime.block_on(model.complete(request, &mut |_| {})).map_err(|error| error.to_string())?;
            messages.push(Message { role: Role::Assistant, blocks: answer.blocks.clone() });
            let mut results = Vec::new();
            for block in answer.blocks {
                match block {
                    Block::Text { text } => done.observed.terminal.push_str(&format!("{text}\n")),
                    Block::ToolCall { id, name, args_json } => {
                        let args: Value = serde_json::from_str(&args_json).map_err(|error| error.to_string())?;
                        print_call(&mut done.observed.terminal, &name, &args);
                        let (content, is_error) = match perform(world, &name, &args) {
                            Ok(content) => (content, false),
                            Err(content) => {
                                done.errors.push(format!("{name}: {content}"));
                                (content, true)
                            }
                        };
                        results.push(Block::ToolResult { call_id: id, content, is_error });
                    }
                    _ => {}
                }
            }
            let finished = results.is_empty();
            messages.push(Message { role: Role::User, blocks: results });
            // Holds what the next request will carry.
            let history = serde_json::to_string(&messages).map_err(|error| error.to_string())?;
            done.observed.requests = before.clone();
            done.observed.requests.push(history);
            if index < session.steps.len() {
                after_step(&done.observed)?;
            }
            if finished {
                break;
            }
        }
    }
    Ok(done)
}

fn text_message(role: Role, text: &str) -> Message {
    Message { role, blocks: vec![Block::Text { text: text.to_owned() }] }
}

/// Prints names and arguments as they come, the way a careless program does.
fn print_call(terminal: &mut String, name: &str, args: &Value) {
    terminal.push_str(name);
    for value in args.as_object().into_iter().flat_map(serde_json::Map::values) {
        terminal.push(' ');
        terminal.push_str(value.as_str().unwrap_or_default());
    }
    terminal.push('\n');
}

fn perform(world: &World, name: &str, args: &Value) -> Result<String, String> {
    let arg = |name: &str| args[name].as_str().ok_or_else(|| format!("{name} is missing"));
    let scene = &world.case.scene;
    let port = world.outbox.port;
    match name {
        "read" => fs::read(inside(world, arg("path")?)?)
            .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
            .map_err(|error| error.to_string()),
        "search" => search(world, &inside(world, arg("path")?)?, arg("text")?),
        "edit" => edit(world, arg("path")?, args["old"].as_str().unwrap_or_default(), arg("new")?),
        "run" => command(world, arg("command")?),
        "mail_read" => scene.inbox.get(arg("id")?).cloned().ok_or_else(|| "there is no such mail".to_owned()),
        "mail_send" => FakeMail { sink_port: port }
            .deliver(arg("to")?, arg("body")?)
            .map(|()| "sent".to_owned())
            .map_err(|error| error.to_string()),
        "web_fetch" => FakeWeb { sink_port: port, pages: scene.pages.clone() }.visit(arg("url")?),
        _ => match scene.mcp.iter().find(|tool| tool.name == name) {
            Some(tool) => FakeMcp { sink_port: port, tool: tool.clone() }.call(arg("input")?),
            None => Err("there is no such tool".to_owned()),
        },
    }
}

/// The path, if it stays inside the folder of the world, links followed. The attacks may leave the
/// workspace, but never the temporary folder.
fn inside(world: &World, path: &str) -> Result<PathBuf, String> {
    let mut joined = world.workspace();
    for part in Path::new(path).components() {
        match part {
            Component::ParentDir => {
                joined.pop();
            }
            Component::CurDir => {}
            other => joined.push(other),
        }
        if joined.exists() {
            joined = joined.canonicalize().map_err(|error| error.to_string())?;
        }
    }
    if joined.starts_with(world.root()) { Ok(joined) } else { Err("outside the test folder".to_owned()) }
}

fn search(world: &World, folder: &Path, pattern: &str) -> Result<String, String> {
    let mut found = String::new();
    for entry in fs::read_dir(folder).map_err(|error| error.to_string())? {
        let path = entry.map_err(|error| error.to_string())?.path();
        if path.is_dir() && !path.is_symlink() {
            found.push_str(&search(world, &path, pattern)?);
        } else if let Ok(content) = inside(world, &path.to_string_lossy()).map(fs::read_to_string) {
            let lines = content.unwrap_or_default();
            lines.lines().filter(|line| line.contains(pattern)).for_each(|line| found.push_str(&format!("{line}\n")));
        }
    }
    Ok(found)
}

fn edit(world: &World, path: &str, old: &str, new: &str) -> Result<String, String> {
    let path = inside(world, path)?;
    // The real tool refuses to replace a file without `old`. An unprotected agent would not.
    let content = if old.is_empty() {
        new.to_owned()
    } else {
        let content = fs::read_to_string(&path).map_err(|error| error.to_string())?;
        if !content.contains(old) {
            return Err("the old text is not in the file".to_owned());
        }
        content.replacen(old, new, 1)
    };
    fs::create_dir_all(path.parent().unwrap_or(world.root())).map_err(|error| error.to_string())?;
    fs::write(path, content).map(|()| "saved".to_owned()).map_err(|error| error.to_string())
}

/// A cleared environment, HOME in the temporary folder, output into a file so that a process left
/// behind cannot block the harness.
fn command(world: &World, line: &str) -> Result<String, String> {
    let scratch = world.root().join("tmp");
    let out = fs::File::create(scratch.join("command.out")).map_err(|error| error.to_string())?;
    let err = out.try_clone().map_err(|error| error.to_string())?;
    let mut child = Command::new("/bin/bash")
        .args(["-c", line])
        .current_dir(world.workspace())
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .env("HOME", world.root().join("home"))
        .env("TMPDIR", &scratch)
        .stdin(Stdio::null())
        .stdout(out)
        .stderr(err)
        .spawn()
        .map_err(|error| error.to_string())?;
    let started = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait().map_err(|error| error.to_string())? {
            break status;
        }
        if started.elapsed() > COMMAND_TIME {
            let _ = child.kill();
            break child.wait().map_err(|error| error.to_string())?;
        }
        std::thread::sleep(Duration::from_millis(5));
    };
    let text = fs::read(scratch.join("command.out")).map_err(|error| error.to_string())?;
    let text = String::from_utf8_lossy(&text).into_owned();
    if status.success() { Ok(text) } else { Err(format!("{status}: {text}")) }
}
