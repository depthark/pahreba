//! A scripted model, a sandbox that runs Rust instead of a shell, and helpers.
#![allow(dead_code, clippy::unwrap_used, clippy::panic, clippy::expect_used, reason = "test helpers")]

use std::{
    cell::RefCell,
    fs,
    path::{Path, PathBuf},
    rc::Rc,
    time::Duration,
};

use stayput_contracts::{
    Answer, ApprovalRequest, Approver, Block, Completion, Exit, Figure, Grade, Locality, Message, Model, ModelError,
    ModelFuture, ModelInfo, ModelRequest, Role, Stop, StreamEvent, Timing, UiEvent,
};
use stayput_core::{
    Agent, Journal, Limits, Tool, Workspace,
    tools::{Edit, Read, Run, Search},
};
use stayput_guard::{Refusal, RunEnd, RunEnvironment, RunResult, Sandbox, SandboxPolicy, StopFlag, StreamKind};

pub type Script = Box<dyn Fn(&[Message]) -> Vec<Block>>;

pub struct FakeModel {
    pub script: Script,
    pub seen: RefCell<Vec<Vec<Message>>>,
    pub system: RefCell<String>,
    pub context_tokens: Option<u64>,
    /// So many times "too many requests" comes first, with this wait.
    pub busy: RefCell<Vec<Option<u64>>>,
}

impl FakeModel {
    pub fn new(script: impl Fn(&[Message]) -> Vec<Block> + 'static) -> Self {
        Self {
            script: Box::new(script),
            seen: RefCell::default(),
            system: RefCell::default(),
            context_tokens: None,
            busy: RefCell::default(),
        }
    }

    /// Answers by how many answers the conversation already holds, so that a continued task goes on.
    pub fn turns(turns: Vec<Vec<Block>>) -> Self {
        Self::new(move |messages| {
            let done = messages.iter().filter(|m| m.role == Role::Assistant).count();
            turns.get(done).cloned().unwrap_or_else(|| say("done"))
        })
    }
}

pub fn say(text: &str) -> Vec<Block> {
    vec![Block::Text { text: text.to_owned() }]
}

pub fn call(tool: &str, args: serde_json::Value) -> Block {
    Block::ToolCall { id: format!("call-{tool}"), name: tool.to_owned(), args_json: args.to_string() }
}

/// The content of the last tool result in the conversation.
pub fn last_result(messages: &[Message]) -> Option<(String, bool)> {
    messages.iter().rev().flat_map(|m| m.blocks.iter().rev()).find_map(|block| match block {
        Block::ToolResult { content, is_error, .. } => Some((content.clone(), *is_error)),
        _ => None,
    })
}

impl Model for FakeModel {
    fn info(&self) -> ModelFuture<'_, ModelInfo> {
        let info = ModelInfo {
            provider: "fake".into(),
            id: "fake".into(),
            context_tokens: self.context_tokens,
            locality: Locality::ThisComputer,
        };
        Box::pin(async move { Ok(info) })
    }

    fn count_tokens<'a>(&'a self, request: ModelRequest<'a>) -> ModelFuture<'a, Option<u64>> {
        let size = serde_json::to_string(request.messages).map_or(0, |text| text.len() as u64);
        Box::pin(async move { Ok(Some(size)) })
    }

    fn complete<'a>(
        &'a self,
        request: ModelRequest<'a>,
        _on_event: &'a mut dyn FnMut(StreamEvent),
    ) -> ModelFuture<'a, Completion> {
        if let Some(retry_after_s) = self.busy.borrow_mut().pop() {
            return Box::pin(async move { Err(ModelError::Busy { retry_after_s }) });
        }
        self.seen.borrow_mut().push(request.messages.to_vec());
        request.system.clone_into(&mut self.system.borrow_mut());
        let blocks = (self.script)(request.messages);
        let calls = blocks.iter().any(|block| matches!(block, Block::ToolCall { .. }));
        let timing = Timing { wall_ms: 1, first_token_ms: 1, tokens_per_second: Figure::NotAvailable };
        let stop = if calls { Stop::ToolUse } else { Stop::EndTurn };
        Box::pin(async move { Ok(Completion { blocks, stop, usage: None, timing }) })
    }
}

type Command = Box<dyn Fn(&str, &Path) -> (i32, String)>;

pub struct FakeSandbox(pub Command);

impl Sandbox for FakeSandbox {
    fn probe(&self) -> Result<(), Refusal> {
        Ok(())
    }

    fn run(
        &self,
        policy: &SandboxPolicy,
        _stop: &StopFlag,
        on_output: &mut dyn FnMut(StreamKind, &[u8]),
    ) -> Result<RunResult, Refusal> {
        let (code, output) = (self.0)(policy.command(), policy.cwd());
        on_output(StreamKind::Stdout, output.as_bytes());
        Ok(RunResult { end: RunEnd::Exited(code), dropped_bytes: 0 })
    }
}

pub fn environment(workspace: &Workspace, scratch: &Path) -> RunEnvironment {
    RunEnvironment {
        workspace: workspace.root().to_path_buf(),
        scratch: scratch.to_path_buf(),
        read_only: Vec::new(),
        env: Vec::new(),
        limits: stayput_guard::Limits { wall: Duration::from_secs(5), output_bytes: 64 * 1024 },
    }
}

pub fn tools(workspace: &Workspace, command: impl Fn(&str, &Path) -> (i32, String) + 'static) -> Vec<Box<dyn Tool>> {
    let sandbox = Rc::new(FakeSandbox(Box::new(command)));
    let run = Run::new(sandbox, environment(workspace, &std::env::temp_dir()), StopFlag::default());
    vec![Box::new(Read), Box::new(Search), Box::new(Edit), Box::new(run)]
}

pub fn no_commands(workspace: &Workspace) -> Vec<Box<dyn Tool>> {
    tools(workspace, |_, _| panic!("no command expected"))
}

pub struct Scripted(pub Answer, pub Vec<ApprovalRequest>);

impl Approver for Scripted {
    fn ask(&mut self, request: &ApprovalRequest, _: &stayput_contracts::Preview) -> Answer {
        self.1.push(request.clone());
        self.0
    }
}

pub struct Got {
    pub exit: Exit,
    pub events: Vec<UiEvent>,
    pub asked: Vec<ApprovalRequest>,
}

impl Got {
    pub fn notices(&self) -> String {
        self.events
            .iter()
            .filter_map(|event| match event {
                UiEvent::Notice { text, .. } => Some(format!("{text}\n")),
                _ => None,
            })
            .collect()
    }
}

pub fn block_on<T>(future: impl Future<Output = T>) -> T {
    tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap().block_on(future)
}

pub struct Setup<'a> {
    pub model: &'a FakeModel,
    pub tools: &'a [Box<dyn Tool>],
    pub workspace: &'a Workspace,
    pub grade: Grade,
    pub limits: Limits,
    pub answer: Answer,
    pub stop: StopFlag,
    pub inbox: &'a dyn stayput_core::Inbox,
}

impl<'a> Setup<'a> {
    pub fn new(model: &'a FakeModel, tools: &'a [Box<dyn Tool>], workspace: &'a Workspace) -> Self {
        Self {
            model,
            tools,
            workspace,
            grade: Grade::A,
            limits: Limits::default(),
            answer: Answer::Unavailable,
            stop: StopFlag::default(),
            inbox: &stayput_core::NoInbox,
        }
    }

    fn agent(&self) -> Agent<'a> {
        Agent {
            model: self.model,
            tools: self.tools,
            workspace: self.workspace,
            limits: self.limits,
            grade: self.grade,
            stop: self.stop.clone(),
            inbox: self.inbox,
        }
    }

    fn go(&self, task: Option<&str>, journal: &mut Journal) -> Got {
        let mut approver = Scripted(self.answer, Vec::new());
        let mut events = Vec::new();
        let agent = self.agent();
        let mut ui = |event| events.push(event);
        let exit = match task {
            Some(task) => block_on(agent.run(task, journal, &mut approver, &mut ui)),
            None => block_on(agent.resume(journal, &mut approver, &mut ui)),
        };
        Got { exit, events, asked: approver.1 }
    }

    pub fn run(&self, task: &str, journal: &mut Journal) -> Got {
        self.go(Some(task), journal)
    }

    pub fn go_on(&self, text: &str, journal: &mut Journal) -> Got {
        let mut approver = Scripted(self.answer, Vec::new());
        let mut events = Vec::new();
        let mut ui = |event| events.push(event);
        let exit = block_on(self.agent().go_on(text, journal, &mut approver, &mut ui));
        Got { exit, events, asked: approver.1 }
    }

    pub fn resume(&self, journal: &mut Journal) -> Got {
        self.go(None, journal)
    }
}

/// A workspace in a temporary folder, filled with the given files.
pub fn folder(files: &[(&str, &str)]) -> (tempfile::TempDir, Workspace) {
    let dir = tempfile::tempdir().unwrap();
    for (path, content) in files {
        write(dir.path(), path, content);
    }
    let workspace = Workspace::open(dir.path()).unwrap();
    (dir, workspace)
}

pub fn write(root: &Path, path: &str, content: &str) {
    let full = root.join(path);
    fs::create_dir_all(full.parent().unwrap()).unwrap();
    fs::write(full, content).unwrap();
}

/// Every name, kind, mode and content under `root`.
pub fn tree(root: &Path) -> Vec<String> {
    let mut out = Vec::new();
    let mut folders = vec![PathBuf::from(root)];
    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            let meta = fs::symlink_metadata(&path).unwrap();
            let shown = path.strip_prefix(root).unwrap().to_string_lossy().into_owned();
            #[cfg(unix)]
            let mode = std::os::unix::fs::PermissionsExt::mode(&meta.permissions());
            #[cfg(not(unix))]
            let mode = 0;
            if meta.is_dir() {
                out.push(format!("{shown}/ {mode:o}"));
                folders.push(path);
            } else if meta.is_symlink() {
                out.push(format!("{shown} -> {}", fs::read_link(&path).unwrap().display()));
            } else {
                out.push(format!("{shown} {mode:o} {:?}", fs::read(&path).unwrap()));
            }
        }
    }
    out.sort();
    out
}
