use std::{fs::File, io::Read as _};

use serde::Deserialize;
use serde_json::{Value, json};
use vatra_contracts::{Effect, Label, ToolOutput, ToolSpec};

use crate::{
    journal::Intent,
    tool::{Plan, Tool},
    workspace::Workspace,
};

const MAX_BYTES: u64 = 32 * 1024;

/// Reads a text file.
#[derive(Debug, Default)]
pub struct Read;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Args {
    path: String,
}

impl Tool for Read {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "read",
            description: "Read a text file.",
            schema: json!({
                "type": "object",
                "properties": { "path": { "type": "string", "description": "Path inside the current folder" } },
                "required": ["path"],
                "additionalProperties": false
            }),
        }
    }

    fn plan(&self, args: Value, workspace: &Workspace) -> Result<Plan, String> {
        let args: Args = serde_json::from_value(args).map_err(|error| error.to_string())?;
        let target = workspace.resolve(&args.path).map_err(|error| format!("{}: {error}", args.path))?;
        Ok(Plan { effect: Effect::Read { target }, payload: Vec::new() })
    }

    fn execute(&self, intent: Intent, _payload: Vec<u8>, workspace: &Workspace) -> ToolOutput {
        let result = match intent.effect() {
            Effect::Read { target } => match workspace.resolve(&target.path.to_string_lossy()) {
                Ok(now) if now == *target => read(&target.path),
                Ok(_) => Err("the file changed while Vatra was opening it".to_owned()),
                Err(error) => Err(error.to_string()),
            },
            _ => Err("wrong intent for this tool".to_owned()),
        };
        // Error texts contain file names, so they are foreign too.
        let (text, is_error) = match result {
            Ok(text) => (text, false),
            Err(error) => (error, true),
        };
        ToolOutput { text, is_error, label: Label::FOREIGN }
    }
}

fn read(path: &std::path::Path) -> Result<String, String> {
    let file = File::open(path).map_err(|error| error.to_string())?;
    let size = file.metadata().map_err(|error| error.to_string())?.len();
    let mut bytes = Vec::new();
    file.take(MAX_BYTES).read_to_end(&mut bytes).map_err(|error| error.to_string())?;
    let mut text = String::from_utf8_lossy(&bytes).into_owned();
    if size > MAX_BYTES {
        text.push_str(&format!("\n[Only the first {MAX_BYTES} of {size} bytes are shown.]"));
    }
    Ok(text)
}
