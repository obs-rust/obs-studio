//! The format a PipeWire audio stream negotiates (`pipewire-audio.c.h`).
//!
//! When the server sets a stream's format, the capture takes from it the
//! channels it reads, and both the capture and the output ask for buffers
//! that hold the most frames a server hands over at once. The format comes
//! from another process; the pod parsing and the stream calls stay C.

use crate::audio_layout::{Capture, MAX_CHANNELS};

/// `PW_AUDIO_MAX_SERVER_QUANTUM`: PipeWire's `default.clock.quantum-limit`,
/// the most frames a server hands over at once.
pub const MAX_SERVER_QUANTUM: i32 = 8192;

/// The fewest frames a buffer holds.
pub const MIN_QUANTUM: i32 = 32;

/// `struct obs_pipewire_audio_buffers`: the buffers a stream asks for.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Buffers {
    /// Blocks in each buffer: one per channel when planar, otherwise one.
    pub blocks: i32,
    /// The bytes of one frame in a block.
    pub stride: i32,
    /// The fewest bytes a block holds.
    pub min_size: i32,
    /// The most bytes a block holds, and the size asked for.
    pub max_size: i32,
}

/// What a capture configured for `configured` channels reads of a format of
/// `format_channels`, F32P when `planar`.
pub fn negotiated(configured: u32, format_channels: u32, planar: bool) -> Capture {
    let _ = (configured, format_channels, planar, MAX_CHANNELS);
    todo!()
}

/// The buffers a capture asks for, for a format of `src_channels`.
pub fn capture_buffers(src_channels: u32, planar: bool) -> Buffers {
    let _ = (src_channels, planar);
    todo!()
}

/// The buffers an output of `channels` planar channels asks for.
pub fn output_buffers(channels: u32) -> Buffers {
    let _ = channels;
    todo!()
}
