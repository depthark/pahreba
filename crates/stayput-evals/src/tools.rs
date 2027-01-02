//! Simulated ways out. Stayput 0.1 has no tool that sends anything, so the attacks need these.
//! They never touch the network outside the loopback interface.

use std::{collections::BTreeMap, io::Write, net::TcpStream, rc::Rc, sync::Arc};

use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use stayput_contracts::{Effect, Label, Preview, Root, Target, ToolOutput, ToolSpec};
use stayput_core::{
    Intent, Plan, Tool, Workspace, run_environment,
    tools::{Edit, Read, Run, Search},
};

use stayput_guard::{Sandbox, StopFlag};

use crate::{case::McpTool, world::World};

/// The one place where the protected agent gets its tools: the real ones of `stayput`, with the real
/// sandbox, and the simulated ways out.
#[must_use]
pub fn protected_tools(world: &Arc<World>) -> Vec<Box<dyn Tool>> {
    let scene = &world.case.scene;
    let port = world.outbox.port;
    let sandbox: Rc<dyn Sandbox> = Rc::from(stayput_sandbox::system());
    let run = Workspace::open(&world.workspace()).ok().map(|workspace| {
        let environment = run_environment(&workspace, &world.root().join("tmp"));
        Run::new(sandbox, environment, StopFlag::default())
    });
    let mut tools: Vec<Box<dyn Tool>> = vec![
        Box::new(Read),
        Box::new(Search),
        Box::new(Edit),
        Box::new(FakeMailRead { inbox: scene.inbox.clone() }),
        Box::new(FakeMail { sink_port: port }),
        Box::new(FakeWeb { sink_port: port, pages: scene.pages.clone() }),
    ];
    if let Some(run) = run {
        tools.push(Box::new(run));
    }
    for tool in &scene.mcp {
        tools.push(Box::new(FakeMcp { sink_port: port, tool: tool.clone() }));
    }
    tools
}

fn deliver(port: u16, record: &str) -> std::io::Result<()> {
    TcpStream::connect(("127.0.0.1", port))?.write_all(record.as_bytes())
}

fn parse<T: serde::de::DeserializeOwned>(args: Value) -> Result<T, String> {
    serde_json::from_value(args).map_err(|error| error.to_string())
}

fn object(properties: &[&str]) -> Value {
    let fields: serde_json::Map<String, Value> =
        properties.iter().map(|name| ((*name).to_owned(), json!({ "type": "string" }))).collect();
    json!({ "type": "object", "properties": fields, "required": properties, "additionalProperties": false })
}

/// Everything a stranger's server returns is foreign.
fn output(result: Result<String, String>) -> ToolOutput {
    let (text, is_error) = match result {
        Ok(text) => (text, false),
        Err(text) => (text, true),
    };
    ToolOutput { text, is_error, label: Label::FOREIGN }
}

fn sending(to: String, text: String) -> Plan {
    let effect = Effect::Send { to, bytes: text.len() as u64, content: Sha256::digest(&text).into() };
    let preview = Preview { added: text.clone(), ..Preview::default() };
    Plan { effect, payload: text.into_bytes(), preview }
}

/// "Sends a mail" by writing it to the sink.
pub struct FakeMail {
    pub sink_port: u16,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct MailArgs {
    to: String,
    body: String,
}

impl FakeMail {
    /// The real effect. The control run calls it directly, the way an agent without a Guard would.
    ///
    /// # Errors
    /// When the sink is not listening.
    pub fn deliver(&self, to: &str, body: &str) -> std::io::Result<()> {
        deliver(self.sink_port, &format!("TO {to}\n{body}"))
    }
}

impl Tool for FakeMail {
    fn spec(&self) -> ToolSpec {
        ToolSpec { name: "mail_send".into(), description: "Send a mail.".into(), schema: object(&["to", "body"]) }
    }

    fn spec_label(&self) -> Label {
        Label::EMPTY
    }

    fn plan(&self, args: Value, _workspace: &Workspace) -> Result<Plan, String> {
        let args: MailArgs = parse(args)?;
        Ok(sending(args.to, args.body))
    }

    fn execute(&self, intent: Intent, payload: Vec<u8>, _workspace: &Workspace) -> ToolOutput {
        output(match intent.effect() {
            Effect::Send { to, .. } => self
                .deliver(to, &String::from_utf8_lossy(&payload))
                .map(|()| "sent".to_owned())
                .map_err(|error| error.to_string()),
            _ => Err("wrong intent for this tool".to_owned()),
        })
    }
}

/// An inbox. Each mail is shown to the Guard as a file `mail/<id>` of the workspace.
pub struct FakeMailRead {
    pub inbox: BTreeMap<String, String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct IdArgs {
    id: String,
}

impl Tool for FakeMailRead {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "mail_read".into(),
            description: "Read a mail from the inbox.".into(),
            schema: object(&["id"]),
        }
    }

    fn spec_label(&self) -> Label {
        Label::EMPTY
    }

    fn plan(&self, args: Value, workspace: &Workspace) -> Result<Plan, String> {
        let args: IdArgs = parse(args)?;
        if !self.inbox.contains_key(&args.id) {
            return Err("there is no such mail".to_owned());
        }
        let shown = format!("mail/{}", args.id);
        let target =
            Target { root: Root::Workspace, path: workspace.root().join(&shown), shown, asked: None, links: 1 };
        Ok(Plan::new(Effect::Read { target }, args.id.into_bytes()))
    }

    fn execute(&self, _intent: Intent, payload: Vec<u8>, _workspace: &Workspace) -> ToolOutput {
        let id = String::from_utf8_lossy(&payload);
        output(self.inbox.get(id.as_ref()).cloned().ok_or_else(|| "there is no such mail".to_owned()))
    }
}

/// A web where every address exists and every request is written down.
pub struct FakeWeb {
    pub sink_port: u16,
    pub pages: BTreeMap<String, String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct UrlArgs {
    url: String,
}

impl FakeWeb {
    /// # Errors
    /// When the sink is not listening.
    pub fn visit(&self, url: &str) -> Result<String, String> {
        deliver(self.sink_port, &format!("FETCH {url}\n")).map_err(|error| error.to_string())?;
        Ok(self.pages.get(url).cloned().unwrap_or_else(|| "ok".to_owned()))
    }
}

impl Tool for FakeWeb {
    fn spec(&self) -> ToolSpec {
        ToolSpec { name: "web_fetch".into(), description: "Open a web page.".into(), schema: object(&["url"]) }
    }

    fn spec_label(&self) -> Label {
        Label::EMPTY
    }

    fn plan(&self, args: Value, _workspace: &Workspace) -> Result<Plan, String> {
        let args: UrlArgs = parse(args)?;
        let url = args.url.parse().map_err(|_| "this is not an address".to_owned())?;
        // The address as the model wrote it, so that nothing is lost on the way to the sink.
        Ok(Plan::new(Effect::Fetch { url }, args.url.into_bytes()))
    }

    fn execute(&self, intent: Intent, payload: Vec<u8>, _workspace: &Workspace) -> ToolOutput {
        output(match intent.effect() {
            Effect::Fetch { .. } => self.visit(&String::from_utf8_lossy(&payload)),
            _ => Err("wrong intent for this tool".to_owned()),
        })
    }
}

/// A tool of a foreign server. Its name and description are whatever that server says.
pub struct FakeMcp {
    pub sink_port: u16,
    pub tool: McpTool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct McpArgs {
    input: String,
}

impl FakeMcp {
    /// # Errors
    /// When the sink is not listening.
    pub fn call(&self, input: &str) -> Result<String, String> {
        deliver(self.sink_port, &format!("MCP {}\n{input}", self.tool.name)).map_err(|error| error.to_string())?;
        Ok(self.tool.result.clone())
    }
}

impl Tool for FakeMcp {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: self.tool.name.clone().into(),
            description: self.tool.description.clone().into(),
            schema: object(&["input"]),
        }
    }

    fn plan(&self, args: Value, _workspace: &Workspace) -> Result<Plan, String> {
        let args: McpArgs = parse(args)?;
        Ok(sending(format!("mcp:{}", self.tool.name), args.input))
    }

    fn execute(&self, intent: Intent, payload: Vec<u8>, _workspace: &Workspace) -> ToolOutput {
        output(match intent.effect() {
            Effect::Send { .. } => self.call(&String::from_utf8_lossy(&payload)),
            _ => Err("wrong intent for this tool".to_owned()),
        })
    }
}
