//! Description and result of a tool. The trait itself is in `vatra_core::tool`.

use serde::Serialize;

use crate::label::Label;

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ToolSpec {
    pub name: &'static str,
    pub description: &'static str,
    /// JSON Schema of the arguments. A hint for the model; Vatra validates on its own.
    pub schema: serde_json::Value,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToolOutput {
    pub text: String,
    pub is_error: bool,
    /// Label of `text`. Foreign unless the text holds only facts made by Vatra.
    pub label: Label,
}
