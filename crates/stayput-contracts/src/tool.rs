//! Description and result of a tool. The trait itself is in `stayput_core::tool`.

use std::borrow::Cow;

use serde::Serialize;

use crate::label::Label;

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ToolSpec {
    /// Borrowed for Stayput's own tools; owned for tools whose words come from elsewhere.
    pub name: Cow<'static, str>,
    pub description: Cow<'static, str>,
    /// JSON Schema of the arguments. A hint for the model; Stayput validates on its own.
    pub schema: serde_json::Value,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToolOutput {
    pub text: String,
    pub is_error: bool,
    /// Label of `text`. Foreign unless the text holds only facts made by Stayput.
    pub label: Label,
}
