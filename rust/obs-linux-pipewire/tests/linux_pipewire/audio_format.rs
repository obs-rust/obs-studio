//! Tier 1 for the format an audio stream negotiates and the buffers it asks
//! for.

use obs_linux_pipewire::audio_format::{
    Buffers, MAX_SERVER_QUANTUM, capture_buffers, negotiated, output_buffers,
};
use obs_linux_pipewire::audio_layout::MAX_CHANNELS;

const MAX: u32 = MAX_CHANNELS as u32;

#[test]
fn a_capture_reads_the_channels_it_was_configured_for() {
    let cap = negotiated(2, 6, false);
    assert_eq!((cap.channels, cap.src_channels, cap.planar), (2, 6, false));
    let cap = negotiated(6, 2, true);
    assert_eq!((cap.channels, cap.src_channels, cap.planar), (2, 2, true));
}

#[test]
fn a_capture_configured_for_no_channels_reads_as_many_as_libobs_has() {
    for configured in [0, MAX + 1, u32::MAX] {
        let cap = negotiated(configured, 64, true);
        assert_eq!((cap.channels, cap.src_channels), (MAX, 64), "{configured}");
    }
}

#[test]
fn a_format_without_channels_gives_a_capture_nothing_to_read() {
    let cap = negotiated(2, 0, false);
    assert_eq!((cap.channels, cap.src_channels), (0, 0));
}

#[test]
fn an_interleaved_capture_asks_for_one_block_of_whole_frames() {
    assert_eq!(
        capture_buffers(2, false),
        Buffers {
            blocks: 1,
            stride: 8,
            min_size: 32 * 8,
            max_size: MAX_SERVER_QUANTUM * 8,
        }
    );
}

#[test]
fn a_planar_capture_asks_for_a_block_per_channel() {
    assert_eq!(
        capture_buffers(6, true),
        Buffers {
            blocks: 6,
            stride: 4,
            min_size: 32 * 4,
            max_size: MAX_SERVER_QUANTUM * 4,
        }
    );
}

#[test]
fn a_format_without_channels_asks_for_one_channel() {
    let one = capture_buffers(1, false);
    assert_eq!(capture_buffers(0, false), one);
    assert_eq!(capture_buffers(0, true).blocks, 1);
    assert_eq!(capture_buffers(0, true).stride, 4);
}

/// #7669: PipeWire crashed in its data thread when a capture's buffers held
/// fewer frames than the server hands over. They hold 8192.
#[test]
fn every_buffer_holds_the_servers_largest_quantum() {
    for ch in 1..=64 {
        for planar in [false, true] {
            let b = capture_buffers(ch, planar);
            assert_eq!(b.max_size, MAX_SERVER_QUANTUM * b.stride, "{ch} {planar}");
            assert_eq!(b.min_size, 32 * b.stride, "{ch} {planar}");
        }
    }
    let b = output_buffers(8);
    assert_eq!(b.max_size, MAX_SERVER_QUANTUM * b.stride);
}

/// The C multiplies in `int32_t`: from 65,536 interleaved channels on, the
/// sizes overflow. The Rust asks for the largest size a pod holds.
#[test]
fn sizes_too_large_for_a_pod_ask_for_the_largest() {
    let b = capture_buffers(65_536, false);
    assert_eq!(b.stride, 4 * 65_536);
    assert_eq!((b.min_size, b.max_size), (32 * 4 * 65_536, i32::MAX));
    let b = capture_buffers(u32::MAX, false);
    assert_eq!(
        (b.blocks, b.stride, b.min_size, b.max_size),
        (1, i32::MAX, i32::MAX, i32::MAX)
    );
    let b = capture_buffers(u32::MAX, true);
    assert_eq!((b.blocks, b.stride), (i32::MAX, 4));
}

#[test]
fn an_output_asks_for_a_planar_block_per_channel() {
    assert_eq!(
        output_buffers(2),
        Buffers {
            blocks: 2,
            stride: 4,
            min_size: 32 * 4,
            max_size: MAX_SERVER_QUANTUM * 4,
        }
    );
    assert_eq!(output_buffers(u32::MAX).blocks, i32::MAX);
}
