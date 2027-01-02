//! Some providers put a field beside a text or a call and want it back with it, such as a signature.
//! Texts and calls are kept in Stayput's own form, so the field goes into an opaque block before them.

use serde_json::{Map, Value, json};
use stayput_contracts::{Block, ModelError};

use crate::stream::protocol;

/// A block that says: these fields belong to the next item.
pub(crate) fn for_next(provider: &str, fields: Map<String, Value>) -> Option<Block> {
    let raw_json = json!({ "next": fields }).to_string();
    (!fields.is_empty()).then(|| Block::Opaque { provider: provider.to_owned(), raw_json })
}

/// What an opaque block of this provider holds.
pub(crate) enum Kept {
    Next(Map<String, Value>),
    /// To be sent exactly as it is.
    Whole,
}

pub(crate) fn read(raw_json: &str) -> Result<Kept, ModelError> {
    let value: Value =
        serde_json::from_str(raw_json).map_err(|_| protocol("a saved block of the conversation is damaged"))?;
    Ok(match value {
        Value::Object(mut map) if map.len() == 1 && map.contains_key("next") => match map.remove("next") {
            Some(Value::Object(fields)) => Kept::Next(fields),
            _ => return Err(protocol("a saved block of the conversation is damaged")),
        },
        _ => Kept::Whole,
    })
}

/// Puts the waiting fields on an item. What the item already says is never replaced.
pub(crate) fn join(item: &mut Value, waiting: &mut Map<String, Value>) {
    if let Value::Object(item) = item {
        for (name, value) in std::mem::take(waiting) {
            item.entry(name).or_insert(value);
        }
    }
}
