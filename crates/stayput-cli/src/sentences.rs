//! Collects streamed model text into pieces a screen reader can read: whole sentences or lines.

use std::time::{Duration, Instant};

use unicode_segmentation::UnicodeSegmentation;

/// A piece waits at most this long.
const WAIT: Duration = Duration::from_secs(2);
/// Some screen readers misread longer spans.
pub const MAX_CHARS: usize = 999;
/// Longer runs of spaces in code would let a wrapped line start where the model wants.
const MAX_CODE_SPACES: usize = 32;

#[derive(Default)]
pub struct Sentences {
    buffer: String,
    since: Option<Instant>,
    in_code: bool,
}

impl Sentences {
    /// Adds text and returns the pieces that are complete.
    pub fn push(&mut self, text: &str, now: Instant) -> Vec<String> {
        self.buffer.push_str(text);
        let mut out = Vec::new();
        // The buffer is shortened once at the end: taking each piece off its front would move the
        // rest every time, and one delta can hold a whole answer.
        let buffer = std::mem::take(&mut self.buffer);
        let mut rest = buffer.as_str();
        while let Some((line, after)) = rest.split_once('\n') {
            self.line(line, &mut out);
            rest = after;
        }
        let sentences = !self.in_code && !rest.trim_start().starts_with("```");
        loop {
            let long = is_long(rest);
            let sentence = sentences.then(|| first_sentence(rest)).flatten();
            let length = match sentence {
                Some(length) if !is_long(&rest[..length]) => length,
                _ if long => cut_point(rest),
                _ => break,
            };
            let (head, after) = rest.split_at(length);
            self.piece(head, &mut out);
            rest = after;
        }
        self.buffer = rest.to_owned();
        self.since = if self.buffer.is_empty() { None } else { self.since.or(Some(now)) };
        out
    }

    /// Everything that is left.
    pub fn flush(&mut self) -> Vec<String> {
        let rest = std::mem::take(&mut self.buffer);
        self.since = None;
        let mut out = Vec::new();
        self.piece(&rest, &mut out);
        out
    }

    /// After a while what is complete goes out, up to the last space: a word is not cut in two.
    pub fn overdue(&mut self, now: Instant) -> Vec<String> {
        if !self.since.is_some_and(|since| now.duration_since(since) >= WAIT) {
            return Vec::new();
        }
        let complete = |at: &usize| !self.buffer[..*at].trim().is_empty() && !is_number(&self.buffer[..*at]);
        let Some(at) = self.buffer.rfind(char::is_whitespace).filter(complete) else {
            return self.flush();
        };
        let head: String = self.buffer.drain(..at).collect();
        let mut out = Vec::new();
        self.piece(&head, &mut out);
        self.since = Some(now);
        out
    }

    pub fn reset(&mut self) {
        *self = Self::default();
    }

    fn line(&mut self, line: &str, out: &mut Vec<String>) {
        let fence = line.trim_start().starts_with("```");
        let mut rest = line;
        while is_long(rest) {
            let (head, after) = rest.split_at(cut_point(rest));
            self.piece(head, out);
            rest = after;
        }
        self.piece(rest, out);
        self.in_code ^= fence;
    }

    /// Outside code every run of spaces becomes one space.
    fn piece(&self, text: &str, out: &mut Vec<String>) {
        let tidy = if self.in_code {
            limit_spaces(text.trim_end())
        } else {
            text.split_whitespace().collect::<Vec<_>>().join(" ")
        };
        if !tidy.is_empty() {
            out.push(tidy);
        }
    }
}

/// More than [`MAX_CHARS`] characters, found without counting all of a long text.
fn is_long(text: &str) -> bool {
    // A character takes at most four bytes.
    text.len() > 4 * MAX_CHARS || text.char_indices().nth(MAX_CHARS).is_some()
}

/// The length of the first sentence that is followed by more text; the last one may still grow.
///
/// Only the start of the text is looked at, and no more of it than needed, because this is asked
/// once for every sentence. A boundary is sure when a letter follows it in the part looked at: the
/// rules never look further than the next letter.
fn first_sentence(text: &str) -> Option<usize> {
    let mut size = 64;
    loop {
        let end = text.char_indices().nth(size).map_or(text.len(), |(at, _)| at);
        let window = &text[..end];
        let mut length = 0;
        // The number of a list item is not a sentence of its own.
        for segment in window.split_sentence_bounds() {
            length += segment.len();
            if !is_number(segment) {
                break;
            }
        }
        let last = end == text.len() || size >= 2 * MAX_CHARS;
        if last || window[length..].chars().any(char::is_alphabetic) {
            return (length < window.len()).then_some(length);
        }
        size *= 4;
    }
}

/// "12." or "3)": the number in front of a list item.
fn is_number(text: &str) -> bool {
    let digits = text.trim().strip_suffix(['.', ')']).unwrap_or_default();
    !digits.is_empty() && digits.len() <= 3 && digits.bytes().all(|byte| byte.is_ascii_digit())
}

/// Columns a character may take. Never less than it takes, so that a row is never too long.
fn columns(ch: char) -> usize {
    if ch < '\u{1100}' { 1 } else { 2 }
}

pub fn width_of(text: &str) -> usize {
    text.chars().map(columns).sum()
}

/// Rows of at most `room` columns, cut at spaces; only a word longer than a row is cut inside.
pub fn wrap(text: &str, room: usize) -> Vec<&str> {
    let mut rows = Vec::new();
    let mut rest = text;
    loop {
        let mut used = 0;
        let over = |(_, ch): &(usize, char)| {
            used += columns(*ch);
            used > room
        };
        let Some((limit, next)) = rest.char_indices().find(over) else { break };
        let space = if next == ' ' { Some(limit) } else { rest[..limit].rfind(' ') };
        let (row, after) = match space.filter(|at| !rest[..*at].trim().is_empty()) {
            Some(at) => (&rest[..at], &rest[at + 1..]),
            None => rest.split_at(limit.max(next.len_utf8())),
        };
        rows.push(row);
        rest = after;
    }
    if !rest.is_empty() {
        rows.push(rest);
    }
    rows
}

/// Byte position to cut a long text: at the last space in the allowed part, else at its end.
fn cut_point(text: &str) -> usize {
    let limit = text.char_indices().nth(MAX_CHARS).map_or(text.len(), |(index, _)| index);
    text[..limit].rfind(char::is_whitespace).filter(|at| *at > 0).unwrap_or(limit)
}

fn limit_spaces(text: &str) -> String {
    let mut run = 0;
    text.chars()
        .filter(|ch| {
            run = if ch.is_whitespace() { run + 1 } else { 0 };
            run <= MAX_CODE_SPACES
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn feed(chunks: &[&str]) -> (Vec<String>, Vec<String>) {
        let mut sentences = Sentences::default();
        let now = Instant::now();
        let early = chunks.iter().flat_map(|chunk| sentences.push(chunk, now)).collect();
        (early, sentences.flush())
    }

    #[test]
    fn whole_sentences_and_lines() {
        let (early, rest) = feed(&["It costs 3", ".5 euro, e.g", ". today. The se", "cond one.\nThe thi", "rd"]);
        assert_eq!(early, ["It costs 3.5 euro, e.g. today.", "The second one."]);
        assert_eq!(rest, ["The third"]);
    }

    #[test]
    fn a_piece_waits_at_most_two_seconds() {
        let mut sentences = Sentences::default();
        let start = Instant::now();
        assert!(sentences.push("Waiting", start).is_empty());
        assert!(sentences.overdue(start + Duration::from_millis(1900)).is_empty());
        assert_eq!(sentences.overdue(start + WAIT), ["Waiting"]);
    }

    #[test]
    fn long_text_is_cut_under_a_thousand_characters() {
        for text in ["word ".repeat(900), "é".repeat(3000), format!("```\n{}\n", "x".repeat(2500))] {
            let (mut pieces, rest) = feed(&[&text]);
            pieces.extend(rest);
            assert!(pieces.len() > 2);
            assert!(pieces.iter().all(|piece| piece.chars().count() <= MAX_CHARS));
        }
    }

    #[test]
    fn spaces_cannot_push_text_to_a_new_screen_line() {
        let padded = format!("Fine.{}Approval needed.", " ".repeat(200));
        let (mut pieces, rest) = feed(&[&padded]);
        pieces.extend(rest);
        assert_eq!(pieces, ["Fine.", "Approval needed."]);
        let (code, _) = feed(&["```\n    a  b\n", &padded, "\n"]);
        assert_eq!(code[1], "    a  b");
        assert!(code[2].len() < 70, "{}", code[2]);
    }

    #[test]
    fn the_two_second_cap_does_not_cut_a_word() {
        let mut sentences = Sentences::default();
        let start = Instant::now();
        assert!(sentences.push("This has no f", start).is_empty());
        assert_eq!(sentences.overdue(start + WAIT), ["This has no"]);
        assert!(sentences.push("ull stop", start + WAIT).is_empty());
        assert_eq!(sentences.flush(), ["full stop"]);
    }

    #[test]
    fn a_list_number_stays_with_its_item() {
        let (early, rest) = feed(&["Points follow. 1. ", "Book the room. 2. Send it."]);
        let all: Vec<String> = early.into_iter().chain(rest).collect();
        assert_eq!(all, ["Points follow.", "1. Book the room.", "2. Send it."]);
        let mut sentences = Sentences::default();
        let start = Instant::now();
        assert!(sentences.push("12. Book", start).is_empty());
        assert!(sentences.overdue(start + WAIT).iter().all(|piece| piece != "12."));
    }

    /// One delta can hold a whole answer. Taking the pieces off its front one by one must not move
    /// the rest each time: with 4 MB that took minutes in a test build.
    #[test]
    fn a_huge_delta_is_split_in_linear_time() {
        for unit in ["Short one. ", "a line\n", "word ", "x"] {
            let text = unit.repeat(4_000_000 / unit.len());
            let start = Instant::now();
            let (mut pieces, rest) = feed(&[&text]);
            pieces.extend(rest);
            assert!(start.elapsed() < Duration::from_secs(20), "{unit:?}: {:?}", start.elapsed());
            assert!(pieces.iter().all(|piece| piece.chars().count() <= MAX_CHARS), "{unit:?}");
            let kept: usize = pieces.iter().map(|piece| piece.split_whitespace().map(str::len).sum::<usize>()).sum();
            let sent: usize = text.split_whitespace().map(str::len).sum();
            assert_eq!(kept, sent, "{unit:?}");
        }
    }
}
