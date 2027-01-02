//! Tier 3 for the audio layout: the Rust against the original process
//! callbacks (`obs-c-oracle/legacy/linux-pipewire-audio.h`), run on the same
//! memory.
//!
//! Where the original stays inside every block, both read the same samples
//! and write the same frames. Where it does not, the Rust stays inside: that
//! is the intentional difference.

use core::mem::offset_of;

use obs_linux_pipewire::audio_layout::{Capture, Layout, MAX_CHANNELS, capture, output_frames};
use obs_linux_pipewire::frame_layout::Block;
use proptest::prelude::*;
use std::sync::Mutex;

unsafe extern "C" {
    fn oracle_pipewire_audio_capture(
        capture: *const Capture,
        blocks: *const Block,
        n_blocks: u32,
        memory: *const *mut f32,
        rings: *mut f32,
        ring_capacity: u32,
        ring_frames: *mut u32,
    );
    fn oracle_pipewire_audio_output(
        channels: u32,
        quantum: u32,
        requested: u64,
        blocks: *const Block,
        n_blocks: u32,
        memory: *const *mut f32,
        chunk_sizes: *mut u32,
    ) -> u32;
    fn oracle_pipewire_audio_layouts(layout: *mut usize);
}

/// The samples a ring holds at most: the blocks below are smaller.
const RING: usize = 1024;

/// The oracle keeps the buffer it hands the original, and the frames it
/// pulled, in file statics: a capture or output case holds this while it
/// runs it (#8485).
static ORACLE: Mutex<()> = Mutex::new(());

#[test]
fn the_audio_structs_have_the_layout_of_the_c() {
    let mut c = [0usize; 10];
    // SAFETY: the probe writes 10 values.
    unsafe { oracle_pipewire_audio_layouts(c.as_mut_ptr()) };
    let rust = [
        size_of::<Capture>(),
        offset_of!(Capture, channels),
        offset_of!(Capture, src_channels),
        offset_of!(Capture, planar),
        size_of::<Layout>(),
        offset_of!(Layout, frames),
        offset_of!(Layout, planar),
        offset_of!(Layout, offset),
        MAX_CHANNELS,
        MAX_CHANNELS,
    ];
    assert_eq!(c, rust);
}

/// The memory of each block, large enough for whatever the original reads or
/// writes, each sample a different value.
fn memory(blocks: &[Block], at_least: usize) -> Vec<Vec<f32>> {
    let most = blocks
        .iter()
        .map(|block| {
            let end = u64::from(block.maxsize)
                .max(u64::from(block.offset) + u64::from(block.size))
                .max(u64::from(block.offset) + u64::from(blocks[0].size));
            usize::try_from(end / 4 + 2).expect("small blocks")
        })
        .max()
        .unwrap_or(0)
        .max(at_least);
    (0..blocks.len())
        .map(|index| {
            (0..most)
                .map(|sample| (index * 100_000 + sample) as f32)
                .collect()
        })
        .collect()
}

/// A block of at most a few KiB, its chunk near its end or past it.
fn block(sizes: u32) -> impl Strategy<Value = Block> {
    let offset = prop_oneof![4 => Just(0u32), 3 => (0u32..16).prop_map(|n| n * 4), 1 => 0u32..64];
    let spare = prop_oneof![4 => Just(0i64), 2 => 0i64..64, 2 => -40i64..0];
    let flag = || prop::bool::weighted(0.95);
    (0..sizes, offset, spare, flag(), flag()).prop_map(
        |(size, offset, spare, has_data, has_chunk)| {
            let end = (i64::from(size) + i64::from(offset) + spare).max(0);
            Block {
                maxsize: u32::try_from(end).expect("small"),
                offset,
                size,
                stride: 4,
                has_data,
                has_chunk,
            }
        },
    )
}

fn capture_case() -> impl Strategy<Value = (Capture, Vec<Block>)> {
    let sizes = prop_oneof![1 => Just(16u32), 4 => Just(600u32)];
    (1u32..=8, 0u32..3, any::<bool>(), 0usize..=8, sizes).prop_flat_map(
        |(channels, extra, planar, count, sizes)| {
            let capture = Capture {
                channels,
                src_channels: channels + extra,
                planar,
            };
            // Planes that agree on their size are the common case.
            let same = prop::bool::weighted(0.5);
            (
                Just(capture),
                prop::collection::vec(block(sizes), count),
                same,
            )
                .prop_map(|(capture, mut blocks, same)| {
                    if same && let Some(size) = blocks.first().map(|block| block.size) {
                        for block in &mut blocks {
                            block.maxsize = block.maxsize.max(block.offset + size);
                            block.size = size;
                        }
                    }
                    (capture, blocks)
                })
        },
    )
}

/// Whether every read of the original stays inside the valid bytes of its
/// block, and the ones it reads are mapped and have a chunk.
fn original_reads_inside(capture: &Capture, blocks: &[Block]) -> bool {
    let inside = |block: &Block, bytes: u64| {
        block.has_data
            && block.has_chunk
            && bytes <= u64::from(block.size)
            && u64::from(block.offset) + u64::from(block.size) <= u64::from(block.maxsize)
    };
    let Some(first) = blocks.first() else {
        return true;
    };
    let channels = capture.channels as usize;
    if capture.planar && blocks.len() >= channels {
        let frames = u64::from(first.size / 4);
        blocks[..channels]
            .iter()
            .all(|block| inside(block, frames * 4))
    } else {
        inside(first, u64::from(first.size))
    }
}

/// The rings a layout fills from `memory`.
fn rings_of(capture: &Capture, layout: Option<Layout>, memory: &[Vec<f32>]) -> Vec<Vec<f32>> {
    let mut rings = vec![Vec::new(); MAX_CHANNELS];
    let Some(layout) = layout else {
        return rings;
    };
    let frames = layout.frames as usize;
    for (channel, ring) in rings.iter_mut().enumerate().take(capture.channels as usize) {
        *ring = if layout.planar {
            let start = layout.offset[channel] as usize / 4;
            memory[channel][start..start + frames].to_vec()
        } else {
            let start = layout.offset[0] as usize / 4;
            let stride = capture.src_channels as usize;
            (0..frames)
                .map(|frame| memory[0][start + frame * stride + channel])
                .collect()
        };
    }
    rings
}

fn output_case() -> impl Strategy<Value = (u32, u32, u64, Vec<Block>)> {
    let requested = prop_oneof![3 => Just(0u64), 3 => 0u64..700, 1 => any::<u64>()];
    let maxsize = prop_oneof![1 => 0u32..16, 4 => 0u32..3000];
    let flag = || prop::bool::weighted(0.95);
    let output_block = (maxsize, flag(), flag()).prop_map(|(maxsize, has_data, has_chunk)| Block {
        maxsize,
        has_data,
        has_chunk,
        ..Block::default()
    });
    (
        0u32..=9,
        0u32..600,
        requested,
        prop::collection::vec(output_block, 0..=9),
    )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(1024))]

    #[test]
    fn capture_layout_matches_the_original((capture_in, blocks) in capture_case()) {
        let rust = capture(&capture_in, &blocks);
        // A misaligned float read in the original is undefined: only the Rust
        // runs on those, and refuses them.
        if blocks.iter().any(|block| block.has_chunk && block.offset % 4 != 0) {
            let channels = capture_in.channels as usize;
            let read = if capture_in.planar && blocks.len() >= channels { channels } else { 1 };
            if blocks.iter().take(read).any(|block| block.offset % 4 != 0) {
                prop_assert_eq!(rust, None);
            }
            return Ok(());
        }
        let mut memory = memory(&blocks, 0);
        let pointers: Vec<*mut f32> = memory.iter_mut().map(|block| block.as_mut_ptr()).collect();
        let mut rings = vec![0f32; MAX_CHANNELS * RING];
        let mut ring_frames = [0u32; MAX_CHANNELS];
        let count = u32::try_from(blocks.len()).expect("few blocks");
        let guard = ORACLE
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        // SAFETY: each block's memory holds every sample the original reads,
        // and the rings have MAX_CHANNELS * RING samples.
        unsafe {
            oracle_pipewire_audio_capture(
                &capture_in,
                blocks.as_ptr(),
                count,
                pointers.as_ptr(),
                rings.as_mut_ptr(),
                RING as u32,
                ring_frames.as_mut_ptr(),
            );
        }
        drop(guard);
        let original: Vec<Vec<f32>> = (0..MAX_CHANNELS)
            .map(|ring| rings[ring * RING..ring * RING + ring_frames[ring] as usize].to_vec())
            .collect();
        let expected = rings_of(&capture_in, rust, &memory);

        if original_reads_inside(&capture_in, &blocks) {
            prop_assert_eq!(expected, original);
        } else if let Some(layout) = rust {
            // What the original does not promise: every read is inside its
            // block's valid bytes.
            let bytes = u64::from(layout.frames) * 4;
            if layout.planar {
                for (block, offset) in blocks.iter().zip(layout.offset).take(capture_in.channels as usize) {
                    prop_assert_eq!(offset, block.offset);
                    prop_assert!(bytes <= u64::from(block.size));
                    prop_assert!(u64::from(block.offset) + u64::from(block.size) <= u64::from(block.maxsize));
                }
            } else {
                let block = &blocks[0];
                prop_assert!(bytes * u64::from(capture_in.src_channels) <= u64::from(block.size));
                prop_assert!(u64::from(block.offset) + u64::from(block.size) <= u64::from(block.maxsize));
            }
        }
    }

    #[test]
    fn output_frames_match_the_original((channels, quantum, requested, blocks) in output_case()) {
        let mut memory = memory(&blocks, quantum as usize + 2);
        let pointers: Vec<*mut f32> = memory.iter_mut().map(|block| block.as_mut_ptr()).collect();
        let mut chunk_sizes = vec![0u32; blocks.len()];
        let count = u32::try_from(blocks.len()).expect("few blocks");
        let guard = ORACLE
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        // SAFETY: each block's memory holds the quantum, the most the
        // original writes.
        let original = unsafe {
            oracle_pipewire_audio_output(
                channels,
                quantum,
                requested,
                blocks.as_ptr(),
                count,
                pointers.as_ptr(),
                chunk_sizes.as_mut_ptr(),
            )
        };
        drop(guard);
        // The plugin hands over at most MAX_CHANNELS blocks.
        let rust = output_frames(channels, quantum, requested, &blocks[..blocks.len().min(MAX_CHANNELS)]);

        let ch = (channels as usize).min(MAX_CHANNELS);
        let written: Vec<&Block> = if blocks.len() >= ch {
            blocks[..ch].iter().filter(|block| block.has_data && block.has_chunk).collect()
        } else {
            Vec::new()
        };
        // Every chunk the original wrote says what it wrote.
        if blocks.first().is_some_and(|block| block.has_data) {
            for (index, block) in blocks.iter().enumerate().take(ch) {
                if written.iter().any(|w| core::ptr::eq(*w, block)) {
                    prop_assert_eq!(chunk_sizes[index], original * 4);
                }
            }
        }
        if written.iter().all(|block| u64::from(original) * 4 <= u64::from(block.maxsize)) {
            prop_assert_eq!(rust, original);
        } else {
            prop_assert!(rust < original);
        }
        for block in written {
            prop_assert!(u64::from(rust) * 4 <= u64::from(block.maxsize));
        }
    }
}
