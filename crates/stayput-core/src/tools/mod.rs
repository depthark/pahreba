//! The tools of 0.1: read, search, edit, run.

mod edit;
mod read;
mod run;
mod search;

pub use edit::Edit;
pub(crate) use edit::temporary_name;
pub use read::Read;
pub use run::Run;
pub use search::Search;

use serde::de::DeserializeOwned;
use serde_json::Value;
use stayput_contracts::{Label, ToolOutput};

/// Strict: a wrong or unknown argument is an error for the model and is never repaired.
fn parse<T: DeserializeOwned>(args: Value) -> Result<T, String> {
    serde_json::from_value(args).map_err(|error| error.to_string())
}

/// Texts of tools hold file names and file content, so they are foreign.
fn foreign(result: Result<String, String>) -> ToolOutput {
    let (text, is_error) = match result {
        Ok(text) => (text, false),
        Err(error) => (error, true),
    };
    ToolOutput { text, is_error, label: Label::FOREIGN }
}
