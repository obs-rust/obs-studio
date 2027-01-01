//! Tier 1 for the audio layout, starting with what a server should not send.

use obs_linux_pipewire::audio_layout::{Capture, Layout, MAX_CHANNELS, capture, output_frames};
use obs_linux_pipewire::ffi::{
    obs_pipewire_audio_capture_layout, obs_pipewire_audio_output_frames,
};
use obs_linux_pipewire::frame_layout::Block;

const STEREO_PLANAR: Capture = Capture {
    channels: 2,
    src_channels: 2,
    planar: true,
};
const STEREO: Capture = Capture {
    planar: false,
    ..STEREO_PLANAR
};

/// A mapped block of `maxsize` bytes with `size` valid bytes from `offset`.
fn block(maxsize: u32, offset: u32, size: u32) -> Block {
    Block {
        maxsize,
        offset,
        size,
        stride: 4,
        has_data: true,
        has_chunk: true,
    }
}

/// A full block.
fn full(size: u32) -> Block {
    block(size, 0, size)
}

fn planar(frames: u32, offsets: &[u32]) -> Layout {
    let mut offset = [0; MAX_CHANNELS];
    offset[..offsets.len()].copy_from_slice(offsets);
    Layout {
        frames,
        planar: true,
        offset,
    }
}

fn interleaved(frames: u32, offset: u32) -> Layout {
    Layout {
        planar: false,
        ..planar(frames, &[offset])
    }
}

#[test]
fn planar_channels_are_read_from_their_own_blocks() {
    assert_eq!(
        capture(&STEREO_PLANAR, &[full(128), block(256, 64, 128)]),
        Some(planar(32, &[0, 64]))
    );
}

/// The original read as many frames from every plane as plane 0 had.
#[test]
fn a_smaller_plane_limits_the_frames() {
    assert_eq!(
        capture(&STEREO_PLANAR, &[full(128), full(64)]),
        Some(planar(16, &[0, 0]))
    );
    assert_eq!(
        capture(&STEREO_PLANAR, &[full(64), full(128)]),
        Some(planar(16, &[0, 0]))
    );
}

#[test]
fn a_chunk_past_its_block_is_refused() {
    // The offset moves the chunk out of the block.
    assert_eq!(
        capture(&STEREO_PLANAR, &[full(128), block(128, 64, 128)]),
        None
    );
    // The size alone.
    assert_eq!(
        capture(&STEREO_PLANAR, &[full(128), block(64, 0, 128)]),
        None
    );
    assert_eq!(capture(&STEREO, &[block(128, 4, 128)]), None);
    // Sums that overflow 32 bits.
    assert_eq!(capture(&STEREO, &[block(u32::MAX, u32::MAX - 3, 64)]), None);
    // Exactly to the end is fine.
    assert_eq!(
        capture(&STEREO, &[block(132, 4, 128)]),
        Some(interleaved(16, 4))
    );
}

#[test]
fn a_plane_without_memory_or_chunk_is_refused() {
    let unmapped = Block {
        has_data: false,
        ..full(128)
    };
    let no_chunk = Block {
        has_chunk: false,
        ..full(128)
    };
    for bad in [unmapped, no_chunk] {
        assert_eq!(capture(&STEREO_PLANAR, &[full(128), bad]), None);
        assert_eq!(capture(&STEREO_PLANAR, &[bad, full(128)]), None);
        assert_eq!(capture(&STEREO, &[bad]), None);
    }
}

#[test]
fn samples_start_on_a_float() {
    assert_eq!(capture(&STEREO, &[block(256, 2, 128)]), None);
    assert_eq!(
        capture(&STEREO_PLANAR, &[full(128), block(256, 6, 128)]),
        None
    );
}

#[test]
fn interleaved_frames_hold_every_channel_the_server_sends() {
    // 6 channels sent, 2 read: 24 bytes a frame.
    let capture_2_of_6 = Capture {
        src_channels: 6,
        ..STEREO
    };
    assert_eq!(
        capture(&capture_2_of_6, &[block(400, 16, 240)]),
        Some(interleaved(10, 16))
    );
    // A part of a frame at the end is left.
    assert_eq!(
        capture(&capture_2_of_6, &[block(400, 16, 250)]),
        Some(interleaved(10, 16))
    );
    assert_eq!(capture(&STEREO, &[full(8)]), Some(interleaved(1, 0)));
    assert_eq!(capture(&STEREO, &[full(7)]), None);
}

/// F32P with fewer blocks than channels is read as interleaved from block 0,
/// as the original did.
#[test]
fn planar_with_too_few_blocks_reads_block_0() {
    assert_eq!(
        capture(&STEREO_PLANAR, &[full(128)]),
        Some(interleaved(16, 0))
    );
}

#[test]
fn channel_counts_that_cannot_be_read_are_refused() {
    let blocks = [full(1024); MAX_CHANNELS + 1];
    let count = |channels, src_channels| Capture {
        channels,
        src_channels,
        planar: false,
    };
    assert_eq!(capture(&count(0, 0), &blocks), None);
    assert_eq!(capture(&count(0, 2), &blocks), None);
    assert_eq!(capture(&count(2, 1), &blocks), None);
    assert_eq!(capture(&count(9, 9), &blocks), None);
    assert_eq!(capture(&count(8, u32::MAX), &blocks), None);
    assert_eq!(capture(&count(8, 8), &blocks), Some(interleaved(32, 0)));
    assert_eq!(capture(&STEREO, &[]), None);
}

#[test]
fn a_refused_buffer_leaves_the_layout_alone() {
    let before = planar(7, &[7; MAX_CHANNELS]);
    let mut layout = before;
    let bad = [block(64, 0, 128)];
    let good = [full(128)];
    // SAFETY: every pointer is NULL or valid for what the call does with it.
    unsafe {
        assert!(!obs_pipewire_audio_capture_layout(
            &STEREO,
            bad.as_ptr(),
            1,
            &mut layout
        ));
        assert!(!obs_pipewire_audio_capture_layout(
            core::ptr::null(),
            good.as_ptr(),
            1,
            &mut layout
        ));
        assert!(!obs_pipewire_audio_capture_layout(
            &STEREO,
            core::ptr::null(),
            1,
            &mut layout
        ));
        assert!(!obs_pipewire_audio_capture_layout(
            &STEREO,
            good.as_ptr(),
            1,
            core::ptr::null_mut()
        ));
        assert_eq!(layout, before);
        assert!(obs_pipewire_audio_capture_layout(
            &STEREO,
            good.as_ptr(),
            1,
            &mut layout
        ));
    }
    assert_eq!(layout, interleaved(16, 0));
}

#[test]
fn an_output_writes_its_quantum_or_the_request() {
    let blocks = [full(4096), full(4096)];
    assert_eq!(output_frames(2, 256, 0, &blocks), 256);
    assert_eq!(output_frames(2, 256, 100, &blocks), 100);
    assert_eq!(output_frames(2, 256, 256, &blocks), 256);
    assert_eq!(output_frames(2, 256, 1000, &blocks), 256);
    assert_eq!(output_frames(2, 256, u64::MAX, &blocks), 256);
}

#[test]
fn an_output_writes_no_more_than_every_block_holds() {
    assert_eq!(output_frames(2, 256, 0, &[full(400), full(4096)]), 100);
    // The original looked at block 0 only and wrote 256 frames into block 1.
    assert_eq!(output_frames(2, 256, 0, &[full(4096), full(400)]), 100);
    assert_eq!(output_frames(2, 256, 0, &[full(4096), full(402)]), 100);
    assert_eq!(output_frames(2, 256, 0, &[full(4096), full(3)]), 0);
    // The chunk's offset and size say nothing: the output writes from 0.
    assert_eq!(
        output_frames(2, 256, 0, &[full(4096), block(400, 396, 4)]),
        100
    );
}

#[test]
fn an_output_ignores_the_blocks_it_does_not_write() {
    let unmapped = Block {
        has_data: false,
        ..full(4)
    };
    let no_chunk = Block {
        has_chunk: false,
        ..full(4)
    };
    assert_eq!(output_frames(2, 256, 0, &[full(4096), unmapped]), 256);
    assert_eq!(output_frames(2, 256, 0, &[full(4096), no_chunk]), 256);
    // Past the output's channels.
    assert_eq!(
        output_frames(2, 256, 0, &[full(4096), full(4096), full(4)]),
        256
    );
    // Fewer blocks than channels: nothing is written but the pull still
    // runs, for block 0's size, as in the original.
    assert_eq!(output_frames(2, 256, 0, &[full(400)]), 100);
    let nine = [full(4096); MAX_CHANNELS + 1];
    let mut small_ninth = nine;
    small_ninth[MAX_CHANNELS] = full(4);
    assert_eq!(output_frames(9, 256, 0, &small_ninth), 256);
}

#[test]
fn an_output_without_a_mapped_first_block_writes_nothing() {
    let unmapped = Block {
        has_data: false,
        ..full(4096)
    };
    assert_eq!(output_frames(2, 256, 0, &[]), 0);
    assert_eq!(output_frames(2, 256, 0, &[unmapped, full(4096)]), 0);
    // SAFETY: NULL is allowed.
    assert_eq!(
        unsafe { obs_pipewire_audio_output_frames(2, 256, 0, core::ptr::null(), 2) },
        0
    );
    let blocks = [full(4096), full(400)];
    // SAFETY: `blocks` has 2 blocks.
    assert_eq!(
        unsafe { obs_pipewire_audio_output_frames(2, 256, 0, blocks.as_ptr(), 2) },
        100
    );
}
