//! Keeps the start and the end of the output; the middle is dropped and counted.

use std::collections::VecDeque;

use pahreba_guard::StreamKind;

pub(crate) struct Capped {
    head_left: usize,
    tail_room: usize,
    tail: VecDeque<(StreamKind, Vec<u8>)>,
    tail_len: usize,
    dropped: u64,
}

impl Capped {
    pub(crate) fn new(limit: usize) -> Self {
        let head_left = limit / 2;
        Self { head_left, tail_room: limit - head_left, tail: VecDeque::new(), tail_len: 0, dropped: 0 }
    }

    /// The start of the output is passed on at once, the rest is held until the end.
    pub(crate) fn push(&mut self, kind: StreamKind, data: &[u8], out: &mut dyn FnMut(StreamKind, &[u8])) {
        let (head, rest) = data.split_at(data.len().min(self.head_left));
        if !head.is_empty() {
            self.head_left -= head.len();
            out(kind, head);
        }
        if !rest.is_empty() {
            self.tail_len += rest.len();
            self.tail.push_back((kind, rest.to_vec()));
            self.trim();
        }
    }

    fn trim(&mut self) {
        while self.tail_len > self.tail_room {
            let excess = self.tail_len - self.tail_room;
            let Some((_, first)) = self.tail.front_mut() else { return };
            let cut = excess.min(first.len());
            first.drain(..cut);
            if first.is_empty() {
                self.tail.pop_front();
            }
            self.tail_len -= cut;
            self.dropped += cut as u64;
        }
    }

    /// Passes on the end of the output and returns how many bytes were dropped.
    pub(crate) fn finish(self, out: &mut dyn FnMut(StreamKind, &[u8])) -> u64 {
        for (kind, data) in self.tail {
            out(kind, &data);
        }
        self.dropped
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_head_and_tail() {
        let mut kept = Vec::new();
        let mut capped = Capped::new(8);
        let mut out = |_: StreamKind, data: &[u8]| kept.extend_from_slice(data);
        for piece in [&b"abc"[..], b"defgh", b"ij", b"klmnopqrst"] {
            capped.push(StreamKind::Stdout, piece, &mut out);
        }
        assert_eq!(capped.finish(&mut out), 12);
        assert_eq!(kept, b"abcdqrst");
    }
}
