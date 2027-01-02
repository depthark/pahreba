use std::rc::Rc;

use serde::Deserialize;
use serde_json::{Value, json};
use stayput_contracts::{Effect, Label, NetRequest, ToolOutput, ToolSpec};
use stayput_guard::{RunEnd, RunEnvironment, RunResult, Sandbox, StopFlag, StreamKind};

use super::{foreign, parse};
use crate::{
    journal::Intent,
    snapshot,
    tool::{Plan, Tool},
    workspace::Workspace,
};

const MAX_COMMAND: usize = 8 * 1024;

/// Runs a shell command in the sandbox. Saving the workspace and undoing forbidden changes is done
/// by the agent around every `run` effect.
pub struct Run {
    sandbox: Rc<dyn Sandbox>,
    environment: RunEnvironment,
    stop: StopFlag,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Args {
    command: String,
    hosts: Option<Vec<String>>,
}

impl Run {
    #[must_use]
    pub fn new(sandbox: Rc<dyn Sandbox>, environment: RunEnvironment, stop: StopFlag) -> Self {
        Self { sandbox, environment, stop }
    }
}

impl Tool for Run {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "run".into(),
            description: "Run a shell command in the current folder. It has no network unless hosts are named \
                          and the user agrees."
                .into(),
            schema: json!({
                "type": "object",
                "properties": {
                    "command": { "type": "string" },
                    "hosts": { "type": "array", "items": { "type": "string" },
                               "description": "Host names the command has to reach" }
                },
                "required": ["command"],
                "additionalProperties": false
            }),
        }
    }

    fn spec_label(&self) -> Label {
        Label::EMPTY
    }

    fn plan(&self, args: Value, workspace: &Workspace) -> Result<Plan, String> {
        let args: Args = parse(args)?;
        let command = args.command;
        if command.trim().is_empty() || command.len() > MAX_COMMAND || command.contains('\0') {
            return Err("the command is empty, too long or holds a zero byte".to_owned());
        }
        let cwd = workspace.resolve(".").map_err(|error| error.to_string())?;
        let net = args.hosts.map_or(NetRequest::Closed, NetRequest::Hosts);
        let undoable = snapshot::fits(workspace.root(), snapshot::CAPS);
        Ok(Plan::new(Effect::Run { command, cwd, net, undoable }, Vec::new()))
    }

    fn execute(&self, intent: Intent, _payload: Vec<u8>, workspace: &Workspace) -> ToolOutput {
        let policy = intent.permit().sandbox_policy(&self.environment);
        let Some(policy) = policy.filter(|_| self.environment.workspace == workspace.root()) else {
            return foreign(Err("wrong intent or workspace for this tool".to_owned()));
        };
        if self.stop.is_stopped() {
            return foreign(Err("stopped; the command was not started".to_owned()));
        }
        let mut output = Ends::new(self.environment.limits.output_bytes);
        let mut on_output = |_: StreamKind, bytes: &[u8]| output.push(bytes);
        match self.sandbox.run(&policy, &self.stop, &mut on_output) {
            Err(refusal) => foreign(Err(format!("The command did not start: {refusal}."))),
            Ok(RunResult { end, dropped_bytes }) => {
                let status = match end {
                    RunEnd::Exited(code) => format!("Exit code {code}."),
                    RunEnd::TimedOut => "The command ran too long and was stopped.".to_owned(),
                    RunEnd::Stopped => "The command was stopped.".to_owned(),
                };
                let dropped = dropped_bytes + output.dropped;
                let note =
                    if dropped > 0 { format!(" {dropped} bytes of output were left out.") } else { String::new() };
                let mut result = foreign(Ok(format!("{status}{note}\n{}", output.text())));
                result.is_error = end != RunEnd::Exited(0);
                result
            }
        }
    }
}

/// Keeps the start and the end of the output, however much there is.
struct Ends {
    half: usize,
    head: Vec<u8>,
    tail: Vec<u8>,
    dropped: u64,
}

impl Ends {
    fn new(limit: usize) -> Self {
        Self { half: limit / 2, head: Vec::new(), tail: Vec::new(), dropped: 0 }
    }

    fn push(&mut self, bytes: &[u8]) {
        let room = self.half.saturating_sub(self.head.len()).min(bytes.len());
        let (first, rest) = bytes.split_at(room);
        self.head.extend_from_slice(first);
        self.tail.extend_from_slice(rest);
        // Cut only now and then, so that many small pieces do not cost quadratic time.
        if self.tail.len() > 2 * self.half {
            self.cut();
        }
    }

    fn cut(&mut self) {
        let extra = self.tail.len().saturating_sub(self.half);
        self.tail.drain(..extra);
        self.dropped += extra as u64;
    }

    fn text(&mut self) -> String {
        self.cut();
        let mut bytes = self.head.clone();
        if self.dropped > 0 {
            bytes.extend_from_slice(b"\n[...]\n");
        }
        bytes.extend_from_slice(&self.tail);
        String::from_utf8_lossy(&bytes).into_owned()
    }
}
