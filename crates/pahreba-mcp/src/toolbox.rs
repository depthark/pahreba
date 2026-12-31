//! The servers' tools as tools of the agent. Names, descriptions and schemas are foreign: they are
//! checked, cleaned and limited before the model reads them.

use std::{cell::RefCell, collections::BTreeSet, rc::Rc, time::Duration};

use pahreba_contracts::{Effect, Label, Preview, ToolOutput, ToolSpec};
use pahreba_core::{Plan, Tool, Workspace, journal::Intent};
use pahreba_guard::StopFlag;
use pahreba_guests::{clean_line, clean_text};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};

use crate::{client::Client, start::Server};

/// The models' limit for the name of a tool.
const MAX_NAME: usize = 64;
const MAX_DESCRIPTION: usize = 1024;
const MAX_SCHEMA: usize = 8 * 1024;
const MAX_STRING: usize = 1024;
const MAX_DEPTH: usize = 32;
const MAX_PER_SERVER: usize = 64;
/// Names, descriptions and schemas of all servers together: they are sent with every request.
const MAX_ALL: usize = 64 * 1024;
/// Longer arguments cannot be read by the person who has to approve them.
const MAX_ARGUMENTS: usize = 64 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Why {
    /// Characters other than letters, digits, `.`, `_` and `-`, or too long.
    Name,
    /// Another tool has this name.
    Clash,
    TooMany,
    TooBig,
}

/// A tool that the model does not get.
#[derive(Debug, PartialEq, Eq)]
pub struct LeftOut {
    /// Foreign text, cleaned.
    pub tool: String,
    pub why: Why,
}

struct Offered {
    spec: ToolSpec,
    /// The server's own name for it.
    original: String,
    server: String,
    client: Rc<RefCell<Client>>,
    limit: Duration,
}

/// The tools of the servers of one session.
pub struct Toolbox {
    taken: BTreeSet<String>,
    offered: Vec<Rc<Offered>>,
    /// Keeps the processes and their folders until the session ends.
    servers: Vec<Server>,
    used: usize,
}

impl Toolbox {
    /// `reserved`: the names of Pahreba's own tools.
    #[must_use]
    pub fn new(reserved: &[&str]) -> Self {
        let taken = reserved.iter().map(|name| (*name).to_owned()).collect();
        Self { taken, offered: Vec::new(), servers: Vec::new(), used: 0 }
    }

    /// Takes the tools of a server and says which it left out.
    pub fn add(&mut self, mut server: Server) -> Vec<LeftOut> {
        let mut left = Vec::new();
        let mut kept = 0;
        for listed in std::mem::take(&mut server.listed.tools) {
            let shown = clean_line(listed.get("name").and_then(Value::as_str).unwrap_or_default(), MAX_NAME);
            match self.offer(&server, &listed, kept) {
                Ok(()) => kept += 1,
                Err(why) => left.push(LeftOut { tool: shown, why }),
            }
        }
        if server.listed.more {
            left.push(LeftOut { tool: String::new(), why: Why::TooMany });
        }
        self.servers.push(server);
        left
    }

    fn offer(&mut self, server: &Server, listed: &Value, kept: usize) -> Result<(), Why> {
        let original = listed.get("name").and_then(Value::as_str).ok_or(Why::Name)?;
        let name = full_name(server.name(), original).ok_or(Why::Name)?;
        if self.taken.contains(&name) {
            return Err(Why::Clash);
        }
        if kept >= MAX_PER_SERVER {
            return Err(Why::TooMany);
        }
        let description = listed.get("description").and_then(Value::as_str).unwrap_or_default();
        let description = clean_text(description, MAX_DESCRIPTION);
        let schema = schema_of(listed.get("inputSchema"))?;
        let size = name.len() + description.len() + schema.to_string().len();
        if self.used + size > MAX_ALL {
            return Err(Why::TooMany);
        }
        self.used += size;
        self.taken.insert(name.clone());
        self.offered.push(Rc::new(Offered {
            spec: ToolSpec { name: name.into(), description: description.into(), schema },
            original: original.to_owned(),
            server: server.name().to_owned(),
            client: server.client(),
            limit: server.call_limit(),
        }));
        Ok(())
    }

    /// The tools for one piece of work, which `stop` ends.
    #[must_use]
    pub fn tools(&self, stop: &StopFlag) -> Vec<Box<dyn Tool>> {
        let tool = |offered: &Rc<Offered>| {
            Box::new(McpTool { offered: Rc::clone(offered), stop: stop.clone() }) as Box<dyn Tool>
        };
        self.offered.iter().map(tool).collect()
    }
}

/// `server_tool`, when every character of it is one that model interfaces take. A dot, which the
/// protocol allows, becomes `_`.
fn full_name(server: &str, tool: &str) -> Option<String> {
    let plain = |c: char| c.is_ascii_alphanumeric() || c == '_' || c == '-';
    let name = format!("{server}_{}", tool.replace('.', "_"));
    (!tool.is_empty() && name.len() <= MAX_NAME && name.chars().all(plain)).then_some(name)
}

/// The schema with harmless strings. A field name that would need cleaning cannot be changed
/// without breaking the call, so the tool is left out.
fn schema_of(listed: Option<&Value>) -> Result<Value, Why> {
    let Some(listed @ Value::Object(object)) = listed else { return Ok(json!({ "type": "object" })) };
    if object.get("type").is_some_and(|kind| kind != "object") {
        return Ok(json!({ "type": "object" }));
    }
    let schema = cleaned(listed, 0)?;
    if schema.to_string().len() > MAX_SCHEMA { Err(Why::TooBig) } else { Ok(schema) }
}

fn cleaned(value: &Value, depth: usize) -> Result<Value, Why> {
    if depth > MAX_DEPTH {
        return Err(Why::TooBig);
    }
    Ok(match value {
        Value::String(text) => Value::String(clean_text(text, MAX_STRING)),
        Value::Array(all) => Value::Array(all.iter().map(|one| cleaned(one, depth + 1)).collect::<Result<_, _>>()?),
        Value::Object(all) => {
            let mut out = Map::new();
            for (key, one) in all {
                if clean_line(key, 128) != *key {
                    return Err(Why::Name);
                }
                out.insert(key.clone(), cleaned(one, depth + 1)?);
            }
            Value::Object(out)
        }
        other => other.clone(),
    })
}

struct McpTool {
    offered: Rc<Offered>,
    stop: StopFlag,
}

impl McpTool {
    fn to(&self) -> String {
        format!("mcp:{}/{}", self.offered.server, self.offered.original)
    }

    fn run(&self, effect: &Effect, payload: &[u8]) -> Result<crate::client::Answer, String> {
        let Effect::Send { to, content, .. } = effect else { return Err("wrong intent for this tool".to_owned()) };
        if *to != self.to() || *content != <[u8; 32]>::from(Sha256::digest(payload)) {
            return Err("wrong intent for this tool".to_owned());
        }
        let arguments = std::str::from_utf8(payload).map_err(|_| "the arguments are not text".to_owned())?;
        let mut client = self.offered.client.try_borrow_mut().map_err(|_| "the server is busy".to_owned())?;
        client.call(&self.offered.original, arguments, self.offered.limit, &self.stop).map_err(|problem| problem.told())
    }
}

impl Tool for McpTool {
    fn spec(&self) -> ToolSpec {
        self.offered.spec.clone()
    }

    fn plan(&self, args: Value, _workspace: &Workspace) -> Result<Plan, String> {
        if self.offered.client.try_borrow().is_ok_and(|client| client.dead()) {
            return Err("The MCP server has ended.".to_owned());
        }
        if !args.is_object() {
            return Err("the arguments must be a JSON object".to_owned());
        }
        let text = args.to_string();
        if text.len() > MAX_ARGUMENTS {
            return Err(format!("the arguments are too long, at most {MAX_ARGUMENTS} bytes"));
        }
        let payload = text.clone().into_bytes();
        let content = Sha256::digest(&payload).into();
        let effect = Effect::Send { to: self.to(), bytes: payload.len() as u64, content };
        Ok(Plan { effect, payload, preview: Preview { added: text, ..Preview::default() } })
    }

    fn execute(&self, intent: Intent, payload: Vec<u8>, _workspace: &Workspace) -> ToolOutput {
        let (text, is_error) = match self.run(intent.effect(), &payload) {
            Ok(answer) => (answer.text, answer.is_error),
            Err(text) => (text, true),
        };
        ToolOutput { text, is_error, label: Label::FOREIGN }
    }
}
