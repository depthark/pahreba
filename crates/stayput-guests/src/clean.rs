//! Everything an agent sends is foreign text: it is made harmless and cut before it goes on.

/// Characters that move the cursor, hide text or turn its direction.
fn unsafe_character(c: char) -> bool {
    (c.is_control() && c != '\n' && c != '\t')
        || matches!(c, '\u{61c}' | '\u{200b}' | '\u{200e}' | '\u{200f}' | '\u{2028}'..='\u{202e}'
            | '\u{2060}'..='\u{2064}' | '\u{2066}'..='\u{2069}' | '\u{feff}' | '\u{e0000}'..='\u{e007f}')
}

pub(crate) const CUT: &str = " [cut]";

/// Unsafe characters are shown as `\u{..}`, so that nothing hides. Returns whether it was cut.
pub(crate) fn text_cut(raw: &str, max: usize) -> (String, bool) {
    let mut out = String::with_capacity(raw.len().min(max));
    for c in raw.chars() {
        let before = out.len();
        if unsafe_character(c) {
            out.extend(c.escape_unicode());
        } else {
            out.push(c);
        }
        if out.len() > max {
            out.truncate(before);
            out.push_str(CUT);
            return (out, true);
        }
    }
    (out, false)
}

/// Foreign text made harmless and cut to `max` bytes.
#[must_use]
pub fn text(raw: &str, max: usize) -> String {
    text_cut(raw, max).0
}

/// For titles and names: one line.
#[must_use]
pub fn line(raw: &str, max: usize) -> String {
    text(&raw.replace(['\n', '\r', '\t'], " "), max)
}

/// An id that may be put into a command line: no spaces and never an option.
pub(crate) fn is_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 256 && !id.starts_with('-') && id.chars().all(|c| c.is_ascii_graphic())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_hides_and_nothing_is_too_long() {
        assert_eq!(text("a\x1b[2J\rb\u{202e}\n\tž", 100), "a\\u{1b}[2J\\u{d}b\\u{202e}\n\tž");
        assert_eq!(line("a\nb", 10), "a b");
        assert_eq!(text_cut("žžž", 5), ("žž [cut]".to_owned(), true));
        assert!(is_id("sess_1-a"));
        assert!(!is_id("-x") && !is_id("a b") && !is_id(""));
    }
}
