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
        while let Some(end) = self.buffer.find('\n') {
            let line: String = self.buffer.drain(..=end).collect();
            self.line(&line, &mut out);
        }
        if !self.in_code && !self.buffer.trim_start().starts_with("```") {
            // All but the last segment are sentences; the last one may still grow.
            while let Some(first) = self.buffer.split_sentence_bounds().next().map(str::len) {
                if first == self.buffer.len() {
                    break;
                }
                let sentence: String = self.buffer.drain(..first).collect();
                self.piece(&sentence, &mut out);
            }
        }
        while self.buffer.chars().count() > MAX_CHARS {
            let cut = cut_point(&self.buffer);
            let head: String = self.buffer.drain(..cut).collect();
            self.piece(&head, &mut out);
        }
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

    pub fn overdue(&mut self, now: Instant) -> Vec<String> {
        match self.since {
            Some(since) if now.duration_since(since) >= WAIT => self.flush(),
            _ => Vec::new(),
        }
    }

    pub fn reset(&mut self) {
        *self = Self::default();
    }

    fn line(&mut self, line: &str, out: &mut Vec<String>) {
        let fence = line.trim_start().starts_with("```");
        let mut rest = line.trim_end_matches('\n').to_owned();
        while rest.chars().count() > MAX_CHARS {
            let cut = cut_point(&rest);
            let head: String = rest.drain(..cut).collect();
            self.piece(&head, out);
        }
        self.piece(&rest, out);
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
        let (early, rest) = feed(&["Cena je 3", ".5 eur, napr", ". dnes. Dru", "há veta.\nTre", "tia"]);
        assert_eq!(early, ["Cena je 3.5 eur, napr. dnes.", "Druhá veta."]);
        assert_eq!(rest, ["Tretia"]);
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
        for text in ["word ".repeat(900), "č".repeat(3000), format!("```\n{}\n", "x".repeat(2500))] {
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
}
