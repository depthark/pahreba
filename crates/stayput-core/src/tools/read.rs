use std::io::Read as _;

use serde::Deserialize;
use serde_json::{Value, json};
use stayput_contracts::{Effect, Label, ToolOutput, ToolSpec};

use super::{foreign, parse};
use crate::{
    files::{hash, hex},
    journal::{Intent, redact},
    tool::{Plan, Tool},
    workspace::Workspace,
};

/// Larger files cannot be read or edited.
pub(crate) const MAX_BYTES: u64 = 4 * 1024 * 1024;

/// Reads a text file.
#[derive(Debug, Default)]
pub struct Read;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Args {
    path: String,
    offset: Option<usize>,
    limit: Option<usize>,
}

impl Tool for Read {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "read".into(),
            description: "Read a text file. The first line of the answer holds the hash that edit needs.".into(),
            schema: json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "Path inside the current folder" },
                    "offset": { "type": "integer", "minimum": 1, "description": "First line to show" },
                    "limit": { "type": "integer", "minimum": 1, "description": "Number of lines" }
                },
                "required": ["path"],
                "additionalProperties": false
            }),
        }
    }

    fn spec_label(&self) -> Label {
        Label::EMPTY
    }

    fn plan(&self, args: Value, workspace: &Workspace) -> Result<Plan, String> {
        let args: Args = parse(args)?;
        let target = workspace.resolve(&args.path).map_err(|error| format!("{}: {error}", args.path))?;
        // Offset and limit only choose what is shown, so they are not part of the effect.
        let payload = serde_json::to_vec(&(args.offset.unwrap_or(1), args.limit)).map_err(|e| e.to_string())?;
        Ok(Plan::new(Effect::Read { target }, payload))
    }

    fn execute(&self, intent: Intent, payload: Vec<u8>, workspace: &Workspace) -> ToolOutput {
        foreign(match intent.effect() {
            Effect::Read { target } => workspace.open_checked(target).and_then(|file| {
                let mut bytes = Vec::new();
                file.take(MAX_BYTES + 1).read_to_end(&mut bytes).map_err(|error| error.to_string())?;
                let (offset, limit): (usize, Option<usize>) =
                    serde_json::from_slice(&payload).map_err(|error| error.to_string())?;
                show(&bytes, offset, limit)
            }),
            _ => Err("wrong intent for this tool".to_owned()),
        })
    }
}

fn show(bytes: &[u8], offset: usize, limit: Option<usize>) -> Result<String, String> {
    if bytes.len() as u64 > MAX_BYTES {
        return Err(format!("the file is larger than {MAX_BYTES} bytes"));
    }
    // Secrets are found in the whole file, so that choosing lines cannot cut one in half.
    let text = redact(&String::from_utf8_lossy(bytes), stayput_guard::scan_secrets);
    let lines: Vec<&str> = text.split_inclusive('\n').collect();
    let shown: String =
        lines.iter().skip(offset.saturating_sub(1)).take(limit.unwrap_or(usize::MAX)).copied().collect();
    let digest = hex(&hash(bytes));
    Ok(format!("[hash {}, {} lines]\n{shown}", digest.get(..16).unwrap_or_default(), lines.len()))
}
