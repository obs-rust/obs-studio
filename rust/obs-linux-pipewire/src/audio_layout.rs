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

/// The valid bytes of a block the audio reads, from the start of the block,
/// if the block is mapped, its chunk lies inside it and starts on a sample.
fn valid(block: &Block) -> Option<(u32, u32)> {
    let inside = u64::from(block.offset) + u64::from(block.size) <= u64::from(block.maxsize);
    (block.has_data && block.has_chunk && inside && block.offset.is_multiple_of(SAMPLE))
        .then_some((block.offset, block.size))
}

/// Where a capture reads the samples of `blocks`, or `None` when there is
/// nothing to read.
pub fn capture(capture: &Capture, blocks: &[Block]) -> Option<Layout> {
    let channels = usize::try_from(capture.channels).ok()?;
    if channels == 0 || channels > MAX_CHANNELS || capture.src_channels < capture.channels {
        return None;
    }
    let mut layout = Layout::default();
    if capture.planar && blocks.len() >= channels {
        // One block per channel. Each holds the frames its chunk says, and the
        // capture reads as many from each.
        let mut frames = u32::MAX;
        for (offset, block) in layout.offset.iter_mut().zip(&blocks[..channels]) {
            let (start, size) = valid(block)?;
            *offset = start;
            frames = frames.min(size / SAMPLE);
        }
        layout.frames = frames;
        layout.planar = true;
    } else {
        // All channels interleaved in block 0, as the original read F32P with
        // fewer blocks than channels too.
        let (start, size) = valid(blocks.first()?)?;
        let frame = u64::from(SAMPLE) * u64::from(capture.src_channels);
        layout.offset[0] = start;
        layout.frames = u32::try_from(u64::from(size) / frame).ok()?;
    }
    (layout.frames > 0).then_some(layout)
}

/// The frames an output writes to each of its first `channels` blocks.
pub fn output_frames(channels: u32, quantum: u32, requested: u64, blocks: &[Block]) -> u32 {
    let Some(first) = blocks.first().filter(|block| block.has_data) else {
        return 0;
    };
    let mut frames = quantum;
    if requested > 0 && requested < u64::from(frames) {
        frames = u32::try_from(requested).unwrap_or(frames);
    }
    let channels = usize::try_from(channels).map_or(MAX_CHANNELS, |n| n.min(MAX_CHANNELS));
    // The original writes nothing when there are fewer blocks than channels,
    // and only to the blocks that are mapped and have a chunk.
    let written = if blocks.len() >= channels {
        &blocks[..channels]
    } else {
        &[]
    };
    let holds = core::iter::once(first)
        .chain(
            written
                .iter()
                .filter(|block| block.has_data && block.has_chunk),
        )
        .map(|block| block.maxsize / SAMPLE)
        .min()
        .unwrap_or(0);
    frames.min(holds)
}
