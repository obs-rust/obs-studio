//! Reads messages from the pipe through a callback with `fread`'s contract.
//! Stubs (RED).

use crate::message::{PacketInfo, ProtocolError};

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

pub fn fill(_size: usize, _read_at: impl FnMut(usize, usize) -> usize) -> Fill {
    Fill::Empty
}

pub fn read_header(
    _read: impl FnMut(&mut [u8]) -> usize,
    _tracks: u32,
) -> Result<Option<PacketInfo>, ProtocolError> {
    Ok(None)
}

pub fn read_packet(
    _read: impl FnMut(&mut [u8]) -> usize,
) -> Result<Option<PacketInfo>, ProtocolError> {
    Ok(None)
}
