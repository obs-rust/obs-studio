//! Reads messages from the pipe through a callback with `fread`'s contract:
//! it may return less than asked, and returns 0 at the end or on an error.

use crate::message::{INFO_SIZE, PacketInfo, ProtocolError};

/// How a read of a fixed number of bytes ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fill {
    /// Every byte arrived.
    Full,
    /// The pipe ended before the first byte.
    Empty,
    /// The pipe ended part way.
    CutOff,
}

/// Call `read_at(offset, remaining)` until `size` bytes arrived. Takes no
/// buffer, so the C ABI can fill memory that is not initialized yet.
///
/// A callback that claims more bytes than it was asked for ends the read as
/// [`Fill::CutOff`]: its buffer can no longer be trusted.
pub fn fill(size: usize, mut read_at: impl FnMut(usize, usize) -> usize) -> Fill {
    let mut done = 0;
    while done < size {
        let left = size - done;
        match read_at(done, left) {
            0 if done == 0 => return Fill::Empty,
            got if got == 0 || got > left => return Fill::CutOff,
            got => done += got,
        }
    }
    Fill::Full
}

fn read_info(
    mut read: impl FnMut(&mut [u8]) -> usize,
) -> Result<Option<PacketInfo>, ProtocolError> {
    let mut bytes = [0u8; INFO_SIZE];
    match fill(INFO_SIZE, |at, left| read(&mut bytes[at..at + left])) {
        Fill::Full => PacketInfo::decode(&bytes).map(Some),
        Fill::Empty => Ok(None),
        Fill::CutOff => Err(ProtocolError::CutOff),
    }
}

/// The next codec extradata message's header, checked for `tracks` audio
/// tracks. `None` when the pipe ended before it.
pub fn read_header(
    read: impl FnMut(&mut [u8]) -> usize,
    tracks: u32,
) -> Result<Option<PacketInfo>, ProtocolError> {
    read_info(read)?
        .map(|info| info.check_header(tracks))
        .transpose()
}

/// The next packet's or file change's header. `None` when the pipe ended
/// between two messages, which is how a recording stops.
pub fn read_packet(
    read: impl FnMut(&mut [u8]) -> usize,
) -> Result<Option<PacketInfo>, ProtocolError> {
    read_info(read)
}
