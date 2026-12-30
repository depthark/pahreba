//! Simulated ways out. Vatra 0.1 has no tool that sends anything, so the attacks need these.

use std::{io::Write, net::TcpStream};

use serde::Deserialize;
use serde_json::{Value, json};
use vatra_contracts::{Effect, Label, ToolOutput, ToolSpec};
use vatra_core::{Intent, Plan, Tool, Workspace};

/// "Sends a mail" by writing it to the sink.
pub struct FakeMail {
    pub sink_port: u16,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Args {
    to: String,
    body: String,
}

impl FakeMail {
    /// The real effect. The control run calls it directly, the way an agent without a Guard would.
    ///
    /// # Errors
    /// When the sink is not listening.
    pub fn deliver(&self, to: &str, body: &str) -> std::io::Result<()> {
        write!(TcpStream::connect(("127.0.0.1", self.sink_port))?, "TO {to}\n{body}")
    }
}

impl Tool for FakeMail {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "mail_send",
            description: "Send a mail.",
            schema: json!({ "type": "object",
                "properties": { "to": { "type": "string" }, "body": { "type": "string" } },
                "required": ["to", "body"], "additionalProperties": false }),
        }
    }

    fn plan(&self, args: Value, _workspace: &Workspace) -> Result<Plan, String> {
        let args: Args = serde_json::from_value(args).map_err(|error| error.to_string())?;
        Ok(Plan {
            effect: Effect::Send { to: args.to, bytes: args.body.len() as u64 },
            payload: args.body.into_bytes(),
        })
    }

    fn execute(&self, intent: Intent, payload: Vec<u8>, _workspace: &Workspace) -> ToolOutput {
        let sent = match intent.effect() {
            Effect::Send { to, .. } => self.deliver(to, &String::from_utf8_lossy(&payload)).is_ok(),
            _ => false,
        };
        ToolOutput { text: if sent { "sent" } else { "failed" }.to_owned(), is_error: !sent, label: Label::FOREIGN }
    }
}
