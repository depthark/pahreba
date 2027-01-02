//! A permission request of the agent turned into a question for the person, and the answer back.
//! Only "once": a remembered yes would let the agent go on without the person.

use serde_json::{Value, json};
use stayput_contracts::{Answer, session::Question};

use crate::updates::{Tool, list_options};

/// One request of the agent that waits for the person.
#[derive(Debug)]
pub(crate) struct Permission {
    /// Ours, so that a late answer cannot reach another request.
    pub(crate) number: u64,
    /// The id of the request, sent back as it came.
    pub(crate) id: Value,
    pub(crate) tool: Tool,
    allow: Option<String>,
    reject: Option<String>,
}

impl Permission {
    pub(crate) fn new(number: u64, id: Value, tool: Tool, params: &Value) -> Self {
        let find =
            |wanted: &str| list_options(params).find(|(kind, _)| *kind == wanted).map(|(_, option)| option.to_owned());
        Self { number, id, tool, allow: find("allow_once"), reject: find("reject_once") }
    }

    /// Why the person cannot be asked. A command that is not shown in full is never offered.
    pub(crate) fn refused_without_asking(&self) -> Option<&'static str> {
        if self.allow.is_none() {
            return Some("the agent offers no way to allow this only once");
        }
        (self.tool.detail().1 && self.tool.kind != "edit").then_some("it is too long to be shown in full")
    }

    pub(crate) fn question(&self) -> Question {
        let tool = &self.tool;
        let title = if tool.title.is_empty() { "the agent asks for permission".to_owned() } else { tool.title.clone() };
        let (detail, cut) = tool.detail();
        let warning = if cut { "NOT EVERYTHING IS SHOWN.\n" } else { "" };
        let kind = if tool.kind.is_empty() { "unknown" } else { &tool.kind };
        Question::Guest { title, detail: format!("{warning}kind: {kind}\n{detail}") }
    }

    /// The response. Anything but a clear yes is a no.
    pub(crate) fn response(&self, answer: Answer) -> Value {
        let option = match answer {
            Answer::Approved => self.allow.as_ref(),
            Answer::Refused => self.reject.as_ref(),
            Answer::Unavailable => None,
        };
        let outcome = option.map_or_else(
            || json!({ "outcome": "cancelled" }),
            |option| json!({ "outcome": "selected", "optionId": option }),
        );
        json!({ "jsonrpc": "2.0", "id": self.id, "result": { "outcome": outcome } })
    }
}
