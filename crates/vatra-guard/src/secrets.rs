//! CONTRACT: signatures only. Built in wave 2.

use std::ops::Range;

/// Places in `text` that look like credentials. The core cuts them out before anything is stored or
/// shown to a model. A second line of defence: patterns miss things.
#[must_use]
pub fn scan_secrets(_text: &str) -> Vec<Range<usize>> {
    Vec::new()
}

/// Web addresses in a text typed by the user, in the form `Url::as_str` gives.
#[must_use]
pub fn user_urls(_text: &str) -> Vec<String> {
    Vec::new()
}
