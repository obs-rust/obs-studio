//! Tier 3 for the audio consumer: the Rust clock, channels and layouts in
//! the consumer's loop against the original consumer thread
//! (`obs-c-oracle/legacy/linux-pipewire-audio-consumer.h`), on the same
//! batches.

use core::ffi::c_long;
use std::sync::Mutex;

use obs_linux_pipewire::audio_clock::{Clock, channels, chunk_timestamp_ns, quantum, speakers};
use obs_linux_pipewire::audio_layout::MAX_CHANNELS;
use proptest::prelude::*;

/// `struct oracle_pw_batch`.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
struct Batch {
    end_ts: u64,
    rate: i64,
    channels: i64,
    frames: [u32; MAX_CHANNELS],
}

/// `struct oracle_pw_chunk`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Chunk {
    timestamp: u64,
    frames: u32,
    speakers: u32,
    rate: u32,
    channels: u32,
}

unsafe extern "C" {
    fn oracle_pipewire_audio_consumer(
        configured: u32,
        batches: *const Batch,
        n_batches: usize,
        chunks: *mut Chunk,
        max_chunks: usize,
    ) -> usize;
    fn oracle_pipewire_audio_speakers(channels: u32) -> u32;
    fn oracle_pipewire_audio_quantum(raw: i64) -> u32;
    fn oracle_pipewire_audio_chunk_timestamp(end_ts: u64, remaining: u64, rate: u32) -> u64;
}

/// The oracle's stand-ins are global.
static ORACLE: Mutex<()> = Mutex::new(());

const CHUNK_FRAMES: i64 = 512;

fn original(configured: u32, batches: &[Batch]) -> Vec<Chunk> {
    let _lock = ORACLE
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let mut chunks = vec![Chunk::default(); 4096];
    // SAFETY: both slices are valid for their lengths.
    let n = unsafe {
        oracle_pipewire_audio_consumer(
            configured,
            batches.as_ptr(),
            batches.len(),
            chunks.as_mut_ptr(),
            chunks.len(),
        )
    };
    assert!(n <= chunks.len(), "raise the chunk buffer");
    chunks.truncate(n);
    chunks
}

/// The consumer's loop as `pipewire-audio.c.h` has it now, on the Rust.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn ported(configured: u32, batches: &[Batch]) -> Vec<Chunk> {
    let mut rings = [0i64; MAX_CHANNELS];
    let mut clock = Clock::default();
    let mut out = Vec::new();
    for batch in batches {
        for (ring, frames) in rings.iter_mut().zip(batch.frames) {
            *ring += i64::from(frames);
        }
        let ch = channels(configured, batch.channels as c_long);
        let rate = batch.rate as c_long as u32;
        if ch == 0 || rate == 0 {
            continue;
        }
        let read = &mut rings[..ch as usize];
        let avail = read.iter().copied().min().unwrap_or(0);
        if avail <= 0 {
            continue;
        }
        clock.batch(batch.end_ts);
        let mut remaining = avail;
        while remaining > 0 {
            let frames = remaining.min(CHUNK_FRAMES);
            let timestamp = clock.chunk(remaining as u64, frames as u32, rate);
            out.push(Chunk {
                timestamp,
                frames: frames as u32,
                speakers: speakers(ch),
                rate,
                channels: ch,
            });
            for ring in read.iter_mut() {
                *ring -= frames;
            }
            remaining -= frames;
        }
    }
    out
}

fn batch(end_ts: u64, rate: i64, channels: i64, frames: u32) -> Batch {
    let mut all = [0; MAX_CHANNELS];
    all[..channels.clamp(0, MAX_CHANNELS as i64) as usize].fill(frames);
    Batch {
        end_ts,
        rate,
        channels,
        frames: all,
    }
}

fn same(configured: u32, batches: &[Batch]) {
    let original = original(configured, batches);
    assert_eq!(ported(configured, batches), original, "{batches:?}");
}

#[test]
fn a_steady_stream_is_timed_the_same() {
    let batches: Vec<_> = (1..=20)
        .map(|i| batch(i * 21_333_333, 48_000, 2, 1024))
        .collect();
    same(2, &batches);
    assert_eq!(original(2, &batches).len(), 40);
}

#[test]
fn stale_anchors_and_late_buffers_are_timed_the_same() {
    let second = 1_000_000_000;
    same(
        2,
        &[
            batch(second, 48_000, 2, 480),
            batch(second, 48_000, 2, 480),
            batch(second + 1_000_000, 48_000, 2, 960),
            batch(second + 10_000_000, 48_000, 2, 960),
            batch(5, 48_000, 2, 100),
            batch(5, 44_100, 2, 2000),
        ],
    );
}

#[test]
fn channel_counts_are_read_the_same() {
    for configured in [0, 1, 2, 6, 8, 9] {
        for negotiated in [-1, 0, 1, 2, 3, 5, 6, 7, 8, 12] {
            same(configured, &[batch(1_000_000_000, 48_000, negotiated, 600)]);
        }
    }
}

#[test]
fn a_rate_of_0_hands_out_nothing_until_there_is_one() {
    same(
        2,
        &[
            batch(1_000_000, 0, 2, 512),
            batch(2_000_000, 48_000, 2, 512),
        ],
    );
}

#[test]
fn rings_that_differ_are_read_the_same() {
    let mut uneven = batch(1_000_000_000, 48_000, 2, 0);
    uneven.frames[..2].copy_from_slice(&[700, 300]);
    same(2, &[uneven, batch(1_010_000_000, 48_000, 2, 400)]);
}

#[test]
fn the_layouts_and_quantum_are_the_originals() {
    for count in 0..=10 {
        // SAFETY: a pure function.
        assert_eq!(speakers(count), unsafe {
            oracle_pipewire_audio_speakers(count)
        });
    }
    for raw in [
        0,
        -1,
        16,
        32,
        64,
        99,
        128,
        256,
        512,
        1024,
        2048,
        i64::MAX,
        i64::MIN,
        1 << 32 | 256,
    ] {
        // SAFETY: a pure function.
        assert_eq!(
            quantum(raw),
            unsafe { oracle_pipewire_audio_quantum(raw) },
            "{raw}"
        );
    }
}

proptest! {
    #[test]
    fn chunk_timestamps_are_the_originals(
        end_ts in any::<u64>(),
        remaining in 0u64..1 << 20,
        rate in prop_oneof![Just(0u32), 1u32..=384_000],
    ) {
        // SAFETY: a pure function.
        let original = unsafe { oracle_pipewire_audio_chunk_timestamp(end_ts, remaining, rate) };
        prop_assert_eq!(chunk_timestamp_ns(end_ts, remaining, rate), original);
    }

    #[test]
    fn any_batches_are_timed_the_same(
        configured in 0u32..=9,
        batches in prop::collection::vec(
            (
                0u64..3_000_000_000,
                prop_oneof![Just(0i64), Just(44_100), Just(48_000), 1i64..=192_000],
                -1i64..=9,
                prop::array::uniform8(0u32..1500),
            )
                .prop_map(|(end_ts, rate, channels, frames)| Batch { end_ts, rate, channels, frames }),
            0..12,
        ),
    ) {
        let original = original(configured, &batches);
        prop_assert_eq!(ported(configured, &batches), original);
    }
}
