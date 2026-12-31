//! Messages from the supervisor to `pahreba` over one pipe: kind, length, bytes.

use std::io::{self, Read, Write};

/// The supervisor is listening.
pub(crate) const HELLO: u8 = b'H';
pub(crate) const STDOUT: u8 = b'O';
pub(crate) const STDERR: u8 = b'E';
/// The command ended and no process of it is alive. Data: exit code.
pub(crate) const EXIT: u8 = b'X';
/// The command did not start. Data: why.
pub(crate) const REFUSED: u8 = b'R';
/// The program inside the sandbox has started. Only a guest waits for it.
pub(crate) const RUNNING: u8 = b'S';
/// From `pahreba` to the supervisor of a guest: input of the guest, and its end.
pub(crate) const STDIN: u8 = b'I';
pub(crate) const STDIN_END: u8 = b'C';

pub(crate) const MAX: usize = 64 * 1024;

pub(crate) fn write(to: &mut dyn Write, kind: u8, data: &[u8]) -> io::Result<()> {
    let data = data.get(..MAX).unwrap_or(data);
    let length = u32::try_from(data.len()).unwrap_or(0);
    let mut message = Vec::with_capacity(5 + data.len());
    message.push(kind);
    message.extend_from_slice(&length.to_le_bytes());
    message.extend_from_slice(data);
    to.write_all(&message)?;
    to.flush()
}

pub(crate) fn read(from: &mut dyn Read) -> io::Result<(u8, Vec<u8>)> {
    let mut head = [0; 5];
    from.read_exact(&mut head)?;
    let [kind, a, b, c, d] = head;
    let length = u32::from_le_bytes([a, b, c, d]) as usize;
    if length > MAX {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut data = vec![0; length];
    from.read_exact(&mut data)?;
    Ok((kind, data))
}
