//! Makes foreign text safe to print. Every byte that did not come from Stayput goes through here.

/// Replaces characters that control the terminal or hide text with a visible code. Newlines stay
/// only when `keep_lines` is set.
pub fn safe(text: &str, keep_lines: bool) -> String {
    let mut out = String::with_capacity(text.len());
    let mut before = ' ';
    for ch in text.chars() {
        // One mark after a symbol only asks for its colored form, as in a warning sign.
        let colors = ch == '\u{fe0f}' && matches!(before, '\u{2100}'..='\u{2bff}' | '\u{1f000}'..='\u{1faff}');
        before = ch;
        if (ch == '\n' && keep_lines) || colors {
            out.push(ch);
        } else if is_dangerous(ch) {
            out.push_str(&format!("\\u{{{:x}}}", u32::from(ch)));
        } else {
            out.push(ch);
        }
    }
    out
}

/// The same characters in a line of JSON, as `\uXXXX`. They can only stand inside strings there, so
/// the value does not change. `serde_json` escapes only the first 32 control characters itself.
pub fn safe_json(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    for ch in line.chars() {
        if is_dangerous(ch) {
            for unit in ch.encode_utf16(&mut [0; 2]) {
                out.push_str(&format!("\\u{unit:04x}"));
            }
        } else {
            out.push(ch);
        }
    }
    out
}

pub fn is_dangerous(ch: char) -> bool {
    ch.is_control()
        || stayput_guard::is_invisible(ch)
        // Seen as an empty line, an empty cell or nothing.
        || matches!(ch, '\u{2028}' | '\u{2029}' | '\u{2800}' | '\u{fff9}'..='\u{fffb}')
}

#[cfg(test)]
mod tests {
    use super::*;

    const EVIL: &str = "a\u{1b}[2K\r\u{1b}]52;c;aGk=\u{7}\u{202e}txt\u{9b}31m\u{7f}\u{200b}\u{e0041}\u{3164}";

    #[test]
    fn nothing_dangerous_survives() {
        assert!(!safe(EVIL, true).chars().any(is_dangerous));
        assert_eq!(safe("č. 5\nďalej", true), "č. 5\nďalej");
        assert_eq!(safe("a\nb", false), "a\\u{a}b");
    }

    #[test]
    fn every_character_is_covered() {
        for ch in (0..=0x10_ffff).filter_map(char::from_u32) {
            let text = ch.to_string();
            assert!(!safe(&text, false).chars().any(is_dangerous), "{:x}", u32::from(ch));
        }
    }

    #[test]
    fn a_sign_keeps_its_color_and_nothing_hides_behind_it() {
        assert_eq!(safe("\u{26a0}\u{fe0f} careful", false), "\u{26a0}\u{fe0f} careful");
        assert_eq!(safe("\u{26a0}\u{fe0f}\u{fe0f}\u{fe01}", false), "\u{26a0}\u{fe0f}\\u{fe0f}\\u{fe01}");
        assert_eq!(safe("a\u{fe0f}", false), "a\\u{fe0f}");
    }

    #[test]
    fn json_stays_the_same_value() {
        let line = serde_json::to_string(EVIL).unwrap();
        let escaped = safe_json(&line);
        assert!(!escaped.chars().any(is_dangerous), "{escaped}");
        assert_eq!(serde_json::from_str::<String>(&escaped).unwrap(), EVIL);
    }
}
