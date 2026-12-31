//! Splits a hostile stream before anything else sees it.
//!
//! Two outputs: what our emulator reads, and what clients are sent. They differ in one thing that
//! matters for safety: a client's own terminal never gets a sequence that would make it answer (the
//! answer would be typed into the program), write the clipboard or load an image. String sequences
//! never reach the parser library, which would buffer them without a limit.

/// Longest OSC body that is kept. Longer ones are dropped whole.
const MAX_OSC: usize = 8192;
/// Longest CSI that is kept, far above what any program sends.
const MAX_CSI: usize = 128;
/// Largest repeat count of `CSI b`: a few bytes must not mean millions of cells.
const MAX_REPEAT: u32 = 1000;

const ESC: u8 = 0x1b;
const BEL: u8 = 0x07;
const CAN: u8 = 0x18;
const SUB: u8 = 0x1a;
const ENQ: u8 = 0x05;

pub(crate) trait Sink {
    /// Bytes for our emulator.
    fn emulator(&mut self, bytes: &[u8]);
    /// Bytes for the clients.
    fn client(&mut self, bytes: &[u8]);
    /// The body of one complete OSC, without introducer and terminator. `length` counts both.
    fn osc(&mut self, body: &[u8], length: usize);
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum State {
    #[default]
    Ground,
    /// An ESC was read and is held back until the next byte says what it starts.
    Escape,
    Csi,
    Osc,
    OscEscape,
    /// DCS, SOS, PM and APC: nothing of them is used.
    Ignored,
    IgnoredEscape,
}

#[derive(Default)]
pub(crate) struct Scanner {
    state: State,
    buffer: Vec<u8>,
    overflow: bool,
    /// The first bytes of a character that the piece ended in the middle of.
    partial: Vec<u8>,
}

impl Scanner {
    pub(crate) fn feed(&mut self, bytes: &[u8], sink: &mut impl Sink) {
        let mut joined = std::mem::take(&mut self.partial);
        let bytes = if joined.is_empty() {
            bytes
        } else {
            joined.extend_from_slice(bytes);
            &joined
        };
        let mut at = 0;
        while at < bytes.len() {
            if self.state == State::Ground {
                let rest = &bytes[at..];
                let cut = incomplete(rest);
                if cut > 0 && !rest[..rest.len() - cut].iter().any(|&b| b == ESC || b == ENQ) {
                    ground(&rest[..rest.len() - cut], sink);
                    self.partial = rest[rest.len() - cut..].to_vec();
                    return;
                }
                at += ground(rest, sink);
                if at < bytes.len() {
                    // `ground` stopped before an ESC or an ENQ; the latter is dropped.
                    if bytes[at] == ESC {
                        self.state = State::Escape;
                    }
                    at += 1;
                }
            } else if self.step(bytes[at], sink) {
                at += 1;
            }
        }
    }

    /// Handles one byte inside a sequence. False: the state changed, look at the byte again.
    fn step(&mut self, byte: u8, sink: &mut impl Sink) -> bool {
        match self.state {
            State::Ground => false,
            State::Escape => self.escape(byte, sink),
            State::Csi => self.csi(byte, sink),
            State::Osc => self.osc(byte, sink),
            State::OscEscape => {
                if byte == b'\\' {
                    self.finish_osc(2, sink);
                    true
                } else {
                    self.state = State::Escape;
                    false
                }
            }
            State::Ignored => {
                match byte {
                    ESC => self.state = State::IgnoredEscape,
                    CAN | SUB => self.state = State::Ground,
                    _ => {}
                }
                true
            }
            State::IgnoredEscape => {
                if byte == b'\\' {
                    self.state = State::Ground;
                    true
                } else {
                    self.state = State::Escape;
                    false
                }
            }
        }
    }

    fn begin(&mut self, state: State, sink: &mut impl Sink) {
        self.state = state;
        self.buffer.clear();
        self.overflow = false;
        // The held ESC would have aborted whatever was unfinished; CAN does the same.
        sink.emulator(&[CAN]);
        sink.client(&[CAN]);
    }

    fn escape(&mut self, byte: u8, sink: &mut impl Sink) -> bool {
        match byte {
            b'[' => {
                self.state = State::Csi;
                self.buffer.clear();
                self.overflow = false;
            }
            b']' => self.begin(State::Osc, sink),
            b'P' | b'X' | b'^' | b'_' => self.begin(State::Ignored, sink),
            ESC | 0x7f => {}
            // DECID asks for an answer. Our emulator gives it, clients must not.
            b'Z' => {
                sink.emulator(&[ESC, b'Z']);
                self.state = State::Ground;
            }
            CAN | SUB => {
                both(sink, &[ESC, byte]);
                self.state = State::Ground;
            }
            ENQ => {}
            0..=0x1f => both(sink, &[byte]),
            _ => {
                both(sink, &[ESC]);
                self.state = State::Ground;
                return false;
            }
        }
        true
    }

    fn csi(&mut self, byte: u8, sink: &mut impl Sink) -> bool {
        match byte {
            ESC => self.state = State::Escape,
            CAN | SUB => {
                both(sink, &[byte]);
                self.state = State::Ground;
            }
            ENQ | 0x7f => {}
            0..=0x1f => both(sink, &[byte]),
            0x20..=0x3f => {
                if self.buffer.len() < MAX_CSI {
                    self.buffer.push(byte);
                } else {
                    self.overflow = true;
                }
            }
            0x40..=0x7e => {
                if !self.overflow {
                    finish_csi(&self.buffer, byte, sink);
                }
                self.state = State::Ground;
            }
            // Not ASCII: no valid CSI contains it.
            _ => {
                both(sink, &[CAN]);
                self.state = State::Ground;
                return false;
            }
        }
        true
    }

    fn osc(&mut self, byte: u8, sink: &mut impl Sink) -> bool {
        match byte {
            BEL => self.finish_osc(1, sink),
            ESC => self.state = State::OscEscape,
            CAN | SUB => self.state = State::Ground,
            _ if self.buffer.len() < MAX_OSC => self.buffer.push(byte),
            _ => self.overflow = true,
        }
        true
    }

    fn finish_osc(&mut self, terminator: usize, sink: &mut impl Sink) {
        self.state = State::Ground;
        if !self.overflow {
            sink.osc(&self.buffer, self.buffer.len() + 2 + terminator);
        }
    }
}

fn both(sink: &mut impl Sink, bytes: &[u8]) {
    sink.emulator(bytes);
    sink.client(bytes);
}

/// Passes plain bytes up to the next ESC or ENQ and says how many there were. The C1 controls
/// written as UTF-8 are left out: some terminals obey them like the sequences filtered here.
fn ground(bytes: &[u8], sink: &mut impl Sink) -> usize {
    let end = bytes.iter().position(|&b| b == ESC || b == ENQ).unwrap_or(bytes.len());
    let mut start = 0;
    for at in 1..end {
        if bytes[at - 1] == 0xc2 && (0x80..=0x9f).contains(&bytes[at]) {
            both(sink, &bytes[start..at - 1]);
            start = at + 1;
        }
    }
    if start < end {
        both(sink, &bytes[start..end]);
    }
    end
}

/// How many bytes at the end begin a character whose rest has not arrived. Keeping them back means
/// that a client which joins between two pieces never gets half a character.
fn incomplete(bytes: &[u8]) -> usize {
    for back in 1..=bytes.len().min(3) {
        let byte = bytes[bytes.len() - back];
        if byte & 0xc0 != 0x80 {
            let length = match byte {
                0xc2..=0xdf => 2,
                0xe0..=0xef => 3,
                0xf0..=0xf4 => 4,
                _ => 1,
            };
            return if length > back { back } else { 0 };
        }
    }
    0
}

/// Does a terminal answer this, or change the window of the person?
fn asks_or_commands(parameters: &[u8], last: u8) -> bool {
    let intermediate = |wanted: u8| parameters.contains(&wanted);
    match last {
        b'c' | b'n' | b't' | b'x' => true,
        b'p' => intermediate(b'$'),
        b'q' => parameters.first() == Some(&b'>'),
        b'u' => parameters.first() == Some(&b'?') || intermediate(b'&'),
        b'm' | b'S' => parameters.first() == Some(&b'?'),
        b'y' => intermediate(b'*'),
        b'w' => intermediate(b'$'),
        b'P'..=b'R' => intermediate(b'#'),
        _ => false,
    }
}

fn finish_csi(parameters: &[u8], last: u8, sink: &mut impl Sink) {
    let mut sequence = Vec::with_capacity(parameters.len() + 3);
    sequence.extend_from_slice(&[ESC, b'[']);
    match repeat_count(parameters, last) {
        Some(count) if count > MAX_REPEAT => sequence.extend_from_slice(MAX_REPEAT.to_string().as_bytes()),
        _ => sequence.extend_from_slice(parameters),
    }
    sequence.push(last);
    sink.emulator(&sequence);
    if !asks_or_commands(parameters, last) {
        sink.client(&sequence);
    }
}

fn repeat_count(parameters: &[u8], last: u8) -> Option<u32> {
    if last != b'b' {
        return None;
    }
    let digits = parameters.iter().take_while(|b| b.is_ascii_digit());
    Some(digits.fold(0u32, |n, &b| n.saturating_mul(10).saturating_add(u32::from(b - b'0'))))
}
