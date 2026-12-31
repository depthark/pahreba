//! CONTRACT: only the lead architect changes this file.

use pahreba_contracts::{Effect, Label, Preview, ToolOutput, ToolSpec};
use serde_json::Value;

use crate::{journal::Intent, workspace::Workspace};

/// What a tool wants to do. Making a plan changes nothing outside Pahreba.
#[derive(Debug)]
pub struct Plan {
    pub effect: Effect,
    /// Data for `execute`, such as the new content of a file. When it is written or sent, its hash
    /// is part of the effect, and the core checks that before the Guard decides.
    pub payload: Vec<u8>,
    /// Shown to the person before an approval.
    pub preview: Preview,
}

impl Plan {
    /// A plan of an effect that writes and sends nothing.
    #[must_use]
    pub fn new(effect: Effect, payload: Vec<u8>) -> Self {
        Self { effect, payload, preview: Preview::default() }
    }
}

pub trait Tool {
    fn spec(&self) -> ToolSpec;

    /// Who wrote the name, description and schema. The model reads them, so they count as content
    /// of the conversation. A tool that does not say so counts as foreign.
    fn spec_label(&self) -> Label {
        Label::FOREIGN
    }

    /// Checks the model's arguments strictly and names the effect.
    ///
    /// # Errors
    /// A message for the model. Wrong arguments are never repaired.
    fn plan(&self, args: Value, workspace: &Workspace) -> Result<Plan, String>;

    /// Does the effect. The intent proves that the Guard allowed it and the journal knows about it.
    /// It must check again that the target is still the one in the intent.
    fn execute(&self, intent: Intent, payload: Vec<u8>, workspace: &Workspace) -> ToolOutput;
}
