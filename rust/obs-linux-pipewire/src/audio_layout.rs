//! The samples of a PipeWire audio buffer (`pipewire-audio.c.h`).
//!
//! The server says where the samples are and how many there are, in memory it
//! maps into OBS. The capture reads them and the output writes them, so every
//! size is checked against the block it describes. This module gives
//! positions, not pointers: the C adds them to the block's address.

use crate::frame_layout::Block;

/// `MAX_AUDIO_CHANNELS` of libobs.
pub const MAX_CHANNELS: usize = 8;

/// The bytes of one F32 sample.
const SAMPLE: u32 = 4;

/// `struct obs_pipewire_audio_capture`: what a capture reads.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Capture {
    /// The rings to fill.
    pub channels: u32,
    /// The channels the server sends, at least `channels`.
    pub src_channels: u32,
    /// The negotiated format is F32P.
    pub planar: bool,
}

/// `struct obs_pipewire_audio_layout`: where the samples are.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Layout {
    pub frames: u32,
    /// Channel `i` is in block `i` at `offset[i]`. Otherwise all channels are
    /// interleaved in block 0 from `offset[0]`.
    pub planar: bool,
    /// From the start of the block.
    pub offset: [u32; MAX_CHANNELS],
}

/// Where a capture reads the samples of `blocks`, or `None` when there is
/// nothing to read.
pub fn capture(capture: &Capture, blocks: &[Block]) -> Option<Layout> {
    let _ = (capture, blocks, SAMPLE);
    todo!("#7694: the capture's audio layout")
}

/// The frames an output writes to each of its first `channels` blocks.
pub fn output_frames(channels: u32, quantum: u32, requested: u64, blocks: &[Block]) -> u32 {
    let _ = (channels, quantum, requested, blocks);
    todo!("#7694: the output's frame count")
}
