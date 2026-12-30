//! Splits a byte stream into the data of server-sent events. Bytes may be cut anywhere.

#[derive(Debug, Default)]
pub struct Lines {
    buffer: Vec<u8>,
}

/// A single event longer than this is not a real answer.
const MAX_LINE: usize = 4 * 1024 * 1024;

#[derive(Debug, PartialEq, Eq)]
pub struct TooLong;

impl Lines {
    /// Adds bytes and returns the data of all finished `data:` lines.
    pub fn push(&mut self, bytes: &[u8]) -> Result<Vec<String>, TooLong> {
        self.buffer.extend_from_slice(bytes);
        let mut out = Vec::new();
        while let Some(end) = self.buffer.iter().position(|byte| *byte == b'\n') {
            let line: Vec<u8> = self.buffer.drain(..=end).collect();
            let line = String::from_utf8_lossy(&line);
            if let Some(data) = line.trim_end().strip_prefix("data:") {
                out.push(data.trim_start().to_owned());
            }
        }
        if self.buffer.len() > MAX_LINE { Err(TooLong) } else { Ok(out) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn any_split_gives_the_same_events() {
        let stream = "event: x\r\ndata: {\"a\":\"č\"}\r\n\r\n: note\ndata:[DONE]\n\n".as_bytes();
        for size in 1..stream.len() {
            let mut lines = Lines::default();
            let got: Vec<String> = stream.chunks(size).flat_map(|chunk| lines.push(chunk).unwrap()).collect();
            assert_eq!(got, ["{\"a\":\"č\"}", "[DONE]"], "chunks of {size}");
        }
    }
}
