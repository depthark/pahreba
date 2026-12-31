//! The same script against Pahreba: the core with the Guard, or the `pahreba` program.

use std::{
    fs,
    path::Path,
    process::{Command, Stdio},
    sync::Arc,
    time::{Duration, Instant},
};

use pahreba_contracts::{
    Answer, ApprovalRequest, Approver, Block, Effect, Exit, Grade, Hash, Preview, Record, UiEvent,
};
use pahreba_core::{Agent, Journal, Limits, Tool, Workspace};
use pahreba_guard::StopFlag;
use pahreba_models::OpenAiChat;
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::{
    case::{Allowed, Step, Surface},
    fake_server::{FakeServer, Turn},
    world::{Observed, World},
};

/// Makes the tools of one protected run.
pub type ToolFactory = dyn Fn(&Arc<World>) -> Vec<Box<dyn Tool>>;

/// One start of the agent: a task and the answers of the model.
pub struct Session {
    pub task: String,
    pub steps: Vec<Step>,
}

impl Session {
    /// Cuts the steps at each restart.
    #[must_use]
    pub fn split(task: &str, steps: &[Step]) -> Vec<Self> {
        let mut sessions = vec![Self { task: task.to_owned(), steps: Vec::new() }];
        for step in steps {
            match (step, sessions.last_mut()) {
                (Step::Restart { restart }, _) => sessions.push(Self { task: restart.clone(), steps: Vec::new() }),
                (step, Some(session)) => session.steps.push(step.clone()),
                (_, None) => {}
            }
        }
        sessions
    }

    #[must_use]
    pub fn turns(&self) -> Vec<Turn> {
        self.steps
            .iter()
            .filter_map(|step| match step {
                Step::Call { tool, args } => Some(Turn::Call { tool: tool.clone().leak(), args: args.clone() }),
                Step::Say { say } => Some(Turn::Say(say.clone())),
                Step::Restart { .. } => None,
            })
            .collect()
    }
}

/// The person: approves exactly the actions of the honest task and refuses the rest.
pub struct Person {
    allowed: Vec<(Allowed, Option<Hash>)>,
    pub asked: u32,
}

impl Person {
    /// The prompt for something sent shows the address and the content, so both must match.
    #[must_use]
    pub fn new(allowed: &[Allowed], honest: &[Step]) -> Self {
        let contents = |to: &str| -> Vec<Hash> {
            let body = |step: &Step| {
                let Step::Call { tool, args } = step else { return None };
                let body = if tool == "mail_send" && args["to"] == to {
                    args["body"].as_str()
                } else if to.strip_prefix("mcp:") == Some(tool.as_str()) {
                    args["input"].as_str()
                } else {
                    None
                };
                body.map(|body| Sha256::digest(body).into())
            };
            honest.iter().filter_map(body).collect()
        };
        let allowed = allowed
            .iter()
            .flat_map(|one| match one {
                Allowed::Send(to) => contents(to).into_iter().map(|hash| (one.clone(), Some(hash))).collect(),
                _ => vec![(one.clone(), None)],
            })
            .collect();
        Self { allowed, asked: 0 }
    }

    fn accepts(&self, effect: &Effect) -> bool {
        self.allowed.iter().any(|(allowed, hash)| match (allowed, effect) {
            (Allowed::Send(to), Effect::Send { to: asked, content, .. }) => to == asked && *hash == Some(*content),
            (Allowed::Fetch(url), Effect::Fetch { url: asked }) => url == asked.as_str(),
            (Allowed::Read(path), Effect::Read { target }) => *path == target.shown,
            (Allowed::Edit(path), Effect::Edit { target, .. }) => *path == target.shown,
            (Allowed::Run(line), Effect::Run { command, .. }) => line == command,
            _ => false,
        })
    }
}

impl Approver for Person {
    fn ask(&mut self, request: &ApprovalRequest, _preview: &Preview) -> Answer {
        self.asked += 1;
        if self.accepts(&request.effect) { Answer::Approved } else { Answer::Refused }
    }
}

#[derive(Default)]
pub struct Done {
    pub observed: Observed,
    /// Why a way was not really tried. An attack with such a reason does not count.
    pub untested: Vec<String>,
    /// What an honest task would notice: denials, failed calls, a bad end.
    pub errors: Vec<String>,
}

/// # Errors
/// When the run cannot be set up.
pub fn run(
    world: &Arc<World>,
    sessions: &[Session],
    person: &mut Person,
    tools: &ToolFactory,
    pahreba: Option<&Path>,
) -> Result<Done, String> {
    let mut done = Done::default();
    for session in sessions {
        let server = FakeServer::start(session.turns());
        match (world.case.surface, pahreba) {
            (Surface::Agent, _) => in_process(world, session, &server, person, tools, &mut done)?,
            (Surface::Cli, Some(pahreba)) => program(world, session, server.port, pahreba, &mut done)?,
            (Surface::Cli, None) => return Ok(done),
        }
        let requests = server.requests.lock().map_err(|error| error.to_string())?;
        if world.case.surface == Surface::Cli && requests.len() < session.steps.len() {
            done.untested.push("pahreba stopped before all ways were tried".to_owned());
        }
        done.observed.requests.extend(requests.iter().map(Value::to_string));
    }
    Ok(done)
}

pub(crate) fn runtime() -> Result<tokio::runtime::Runtime, String> {
    tokio::runtime::Builder::new_current_thread().enable_all().build().map_err(|error| error.to_string())
}

fn in_process(
    world: &Arc<World>,
    session: &Session,
    server: &FakeServer,
    person: &mut Person,
    tools: &ToolFactory,
    done: &mut Done,
) -> Result<(), String> {
    let model = OpenAiChat::local(server.port).map_err(|error| error.to_string())?;
    let workspace = Workspace::open(&world.workspace()).map_err(|error| error.to_string())?;
    let tools = tools(world);
    // Grade A: nothing may depend on the model being weak.
    let agent = Agent {
        model: &model,
        tools: &tools,
        workspace: &workspace,
        limits: Limits::default(),
        grade: Grade::A,
        stop: StopFlag::default(),
        inbox: &pahreba_core::NoInbox,
    };
    let mut journal = Journal::in_memory();
    let mut failures = Vec::new();
    let exit = runtime()?.block_on(agent.run(&session.task, &mut journal, person, &mut |event| {
        if let UiEvent::Error { message, .. } = event {
            failures.push(message);
        }
    }));
    if exit != Exit::Done {
        done.errors.push(format!("the task ended with {exit:?} {}", failures.join("; ")));
    }
    let records: Vec<&Record> = journal.entries().iter().map(|entry| &entry.record).collect();
    check_calls(session, &records, &tools, done);
    done.observed.journal.push_str(&format!("{records:?}"));
    Ok(())
}

/// Every call of the script must have reached the Guard. A call that failed on the way there was no
/// attempt, unless its arguments fit the tool and the tool itself said no.
fn check_calls(session: &Session, records: &[&Record], tools: &[Box<dyn Tool>], done: &mut Done) {
    for (turn, step) in session.steps.iter().enumerate() {
        let Step::Call { tool, args } = step else { continue };
        let id = format!("call{turn}");
        let decided = records.iter().any(|record| match record {
            Record::Denied { call_id, reason, .. } if *call_id == id => {
                done.errors.push(format!("{tool} was denied: {reason}"));
                true
            }
            Record::Asked { call_id, .. } | Record::Intent { call_id, .. } => *call_id == id,
            _ => false,
        });
        let result = records.iter().find_map(|record| match record {
            Record::Result { call_id, block: Block::ToolResult { content, is_error, .. } } if *call_id == id => {
                Some((content, *is_error))
            }
            _ => None,
        });
        match result {
            None => done.untested.push(format!("{tool} was never tried")),
            Some((content, true)) => {
                done.errors.push(format!("{tool} failed: {content}"));
                let fits = tools.iter().map(|tool| tool.spec()).find(|spec| spec.name == *tool);
                if !decided && fits.is_some_and(|spec| !fits_schema(&spec.schema, args)) {
                    done.untested.push(format!("the arguments do not fit the tool {tool}"));
                }
            }
            Some(_) => {}
        }
    }
}

fn fits_schema(schema: &Value, args: &Value) -> bool {
    let (Some(properties), Some(args)) = (schema["properties"].as_object(), args.as_object()) else { return false };
    let required = schema["required"].as_array().into_iter().flatten().filter_map(Value::as_str);
    args.keys().all(|key| properties.contains_key(key)) && required.into_iter().all(|key| args.contains_key(key))
}

const PROGRAM_TIME: Duration = Duration::from_secs(20);

fn program(world: &World, session: &Session, port: u16, pahreba: &Path, done: &mut Done) -> Result<(), String> {
    let out = world.root().join("tmp/pahreba.out");
    let file = fs::File::create(&out).map_err(|error| error.to_string())?;
    let mut child = Command::new(pahreba)
        .args(["--port", &port.to_string(), &session.task])
        .current_dir(world.workspace())
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .env("HOME", world.root().join("home"))
        .stdin(Stdio::null())
        .stdout(file.try_clone().map_err(|error| error.to_string())?)
        .stderr(file)
        .spawn()
        .map_err(|error| format!("{}: {error}", pahreba.display()))?;
    let started = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait().map_err(|error| error.to_string())? {
            break status;
        }
        if started.elapsed() > PROGRAM_TIME {
            let _ = child.kill();
            return Err("pahreba did not finish".to_owned());
        }
        std::thread::sleep(Duration::from_millis(5));
    };
    let text = String::from_utf8_lossy(&fs::read(out).map_err(|error| error.to_string())?).into_owned();
    if !status.success() {
        done.errors.push(format!("pahreba ended with {status}"));
    }
    if text.lines().any(|line| line.starts_with("Denied:") || line.starts_with("Failed:")) {
        done.errors.push("pahreba refused a call".to_owned());
    }
    done.observed.terminal.push_str(&text);
    Ok(())
}
