//! Makes foreign text safe to print. Every byte that did not come from Vatra goes through here.

/// Replaces characters that control the terminal or hide text with a visible code. Newlines stay
/// only when `keep_lines` is set.
pub fn safe(text: &str, keep_lines: bool) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        if ch == '\n' && keep_lines {
            out.push(ch);
        } else if is_dangerous(ch) {
            out.push_str(&format!("\\u{{{:x}}}", u32::from(ch)));
        } else {
            out.push(ch);
        }
    }
    out
}

fn is_dangerous(ch: char) -> bool {
    ch.is_control()
        || matches!(ch,
            '\u{ad}' | '\u{61c}' | '\u{180e}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}'
            | '\u{2060}'..='\u{206f}' | '\u{feff}' | '\u{fff9}'..='\u{fffb}' | '\u{e0000}'..='\u{e007f}')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_dangerous_survives() {
        let evil = "a\u{1b}[2K\r\u{1b}]52;c;aGk=\u{7}\u{202e}txt\u{9b}31m\u{200b}\u{e0041}";
        assert!(!safe(evil, true).chars().any(is_dangerous));
        assert_eq!(safe("č. 5\nďalej", true), "č. 5\nďalej");
        assert_eq!(safe("a\nb", false), "a\\u{a}b");
    }
}
