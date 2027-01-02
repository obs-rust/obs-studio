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
/// `format_channels`, F32P when `planar`: no more channels than it was
/// configured for (than libobs has when that is not 1 to 8).
pub fn negotiated(configured: u32, format_channels: u32, planar: bool) -> Capture {
    const MAX: u32 = MAX_CHANNELS as u32;
    let most = if (1..=MAX).contains(&configured) {
        configured
    } else {
        MAX
    };
    Capture {
        channels: format_channels.min(most),
        src_channels: format_channels,
        planar,
    }
}

/// `n` as a pod's `Int`, the largest one when it does not fit.
fn pod_int(n: u64) -> i32 {
    i32::try_from(n).unwrap_or(i32::MAX)
}

/// Blocks of `stride` bytes a frame that hold the server's quanta.
fn sized(blocks: u32, stride: u64) -> Buffers {
    Buffers {
        blocks: pod_int(u64::from(blocks)),
        stride: pod_int(stride),
        min_size: pod_int(stride * u64::from(MIN_QUANTUM.unsigned_abs())),
        max_size: pod_int(stride * u64::from(MAX_SERVER_QUANTUM.unsigned_abs())),
    }
}

/// The bytes of one F32 sample.
const SAMPLE: u64 = 4;

/// The buffers a capture asks for, for a format of `src_channels` (one when
/// it has none): a block per channel of one sample a frame when `planar`,
/// otherwise one block of whole frames.
///
/// The C multiplies in `int32_t` and overflows from 65,536 interleaved
/// channels on; here a size that does not fit in a pod asks for the largest.
/// `spa_format_audio_raw_parse` refuses more than 64 channels.
pub fn capture_buffers(src_channels: u32, planar: bool) -> Buffers {
    if planar {
        sized(src_channels.max(1), SAMPLE)
    } else {
        sized(1, SAMPLE * u64::from(src_channels.max(1)))
    }
}

/// The buffers an output of `channels` planar channels asks for: a block per
/// channel of one sample a frame.
pub fn output_buffers(channels: u32) -> Buffers {
    sized(channels, SAMPLE)
}
