//! Text written by a program is foreign: this is what may leave the grid and be shown.

/// Controls and invisible formatting that reorders or hides text. Joiners stay: emoji need them.
pub(crate) fn is_hidden(c: char) -> bool {
    c.is_control()
        || matches!(c, '\u{061c}' | '\u{200b}' | '\u{200e}' | '\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{2069}' | '\u{feff}')
}

/// Without hidden characters and at most `max` characters long.
pub(crate) fn clean(text: &str, max: usize) -> String {
    text.chars().filter(|&c| !is_hidden(c)).take(max).collect()
}

/// Like [`clean`], but line breaks stay.
pub(crate) fn clean_lines(text: &str, max: usize) -> String {
    text.chars().filter(|&c| c == '\n' || !is_hidden(c)).take(max).collect()
}
