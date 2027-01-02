//! Tier 3 for the format an audio stream negotiates: the Rust against the
//! original format callbacks (`obs-c-oracle/legacy/linux-pipewire-audio-format.h`).

use std::sync::Mutex;

use obs_linux_pipewire::audio_format::{Buffers, capture_buffers, negotiated, output_buffers};
use proptest::prelude::*;

/// `struct oracle_pw_range`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Range {
    def: i32,
    min: i32,
    max: i32,
}

/// `struct oracle_pw_format`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Format {
    requested: bool,
    planar: bool,
    rate: i64,
    channels: i64,
    src_channels: i64,
    buffers: Range,
    blocks: i32,
    size: Range,
    stride: i32,
    data_types: i32,
}

unsafe extern "C" {
    fn oracle_pipewire_audio_capture_format(
        configured: u32,
        channels: u32,
        rate: u32,
        planar: bool,
        result: *mut Format,
    );
    fn oracle_pipewire_audio_output_format(channels: u32, result: *mut Format);
}

/// The oracle's stand-ins are global.
static ORACLE: Mutex<()> = Mutex::new(());

fn lock() -> std::sync::MutexGuard<'static, ()> {
    ORACLE
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// `(1 << SPA_DATA_MemFd) | (1 << SPA_DATA_MemPtr)`.
const DATA_TYPES: i32 = (1 << 2) | (1 << 1);

/// What the callback records for these buffers.
fn request(buffers: Buffers) -> (Range, i32, Range, i32, i32) {
    (
        Range {
            def: 4,
            min: 2,
            max: 16,
        },
        buffers.blocks,
        Range {
            def: buffers.max_size,
            min: buffers.min_size,
            max: buffers.max_size,
        },
        buffers.stride,
        DATA_TYPES,
    )
}

fn recorded(f: &Format) -> (Range, i32, Range, i32, i32) {
    (f.buffers, f.blocks, f.size, f.stride, f.data_types)
}

/// What the callback's `(long)info.rate` leaves in `negotiated_rate`: a
/// `long` has 32 bits on Windows, so rates from 2^31 turn negative there,
/// while Linux keeps the whole `u32` range (#8449).
#[allow(
    clippy::cast_possible_wrap,
    clippy::useless_conversion,
    reason = "the C cast to `long`, whose width depends on the host"
)]
fn held_in_long(rate: u32) -> i64 {
    i64::from(rate as core::ffi::c_long)
}

fn capture_matches(configured: u32, channels: u32, rate: u32, planar: bool) {
    let mut original = Format::default();
    {
        let _lock = lock();
        // SAFETY: `original` is valid for a write.
        unsafe {
            oracle_pipewire_audio_capture_format(
                configured,
                channels,
                rate,
                planar,
                &raw mut original,
            );
        }
    }
    let cap = negotiated(configured, channels, planar);
    assert!(original.requested);
    assert_eq!(
        (
            original.planar,
            original.channels,
            original.src_channels,
            original.rate
        ),
        (
            cap.planar,
            i64::from(cap.channels),
            i64::from(cap.src_channels),
            held_in_long(rate)
        ),
        "capture {configured} {channels} {rate} {planar}"
    );
    assert_eq!(
        recorded(&original),
        request(capture_buffers(cap.src_channels, cap.planar)),
        "capture {configured} {channels} {planar}"
    );
}

fn output_matches(channels: u32) {
    let mut original = Format::default();
    {
        let _lock = lock();
        // SAFETY: `original` is valid for a write.
        unsafe { oracle_pipewire_audio_output_format(channels, &raw mut original) };
    }
    assert!(original.requested);
    assert_eq!(
        recorded(&original),
        request(output_buffers(channels)),
        "output {channels}"
    );
}

#[test]
fn the_capture_callback_matches_the_original_on_every_layout() {
    for configured in [0, 1, 2, 6, 8, 9, u32::MAX] {
        for channels in [0, 1, 2, 3, 6, 8, 9, 64] {
            for planar in [false, true] {
                capture_matches(configured, channels, 48_000, planar);
            }
        }
    }
}

/// The callback stores the rate as a C `long`, so the rates either side of
/// 2^31 and the largest one are checked on every run (#8449).
#[test]
fn the_capture_callback_matches_the_original_on_the_widest_rates() {
    for rate in [0, 48_000, 0x7fff_ffff, 0x8000_0000, u32::MAX] {
        for planar in [false, true] {
            capture_matches(2, 2, rate, planar);
        }
    }
}

#[test]
fn the_output_callback_matches_the_original() {
    for channels in 0..=64 {
        output_matches(channels);
    }
}

proptest! {
    /// Up to 65,535 channels: from 65,536 interleaved ones the C overflows.
    #[test]
    fn the_capture_callback_matches_the_original(
        configured in any::<u32>(),
        channels in 0u32..65_536,
        rate in any::<u32>(),
        planar in any::<bool>(),
    ) {
        capture_matches(configured, channels, rate, planar);
    }

    #[test]
    fn the_output_callback_matches_the_original_on_any_count(channels in 0u32..=i32::MAX.unsigned_abs()) {
        output_matches(channels);
    }
}
