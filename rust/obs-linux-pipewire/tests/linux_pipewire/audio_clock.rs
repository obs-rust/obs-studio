//! Tier 1 for the consumer thread's timestamps, channels and layouts.

use obs_linux_pipewire::audio_clock::{
    Clock, DEFAULT_QUANTUM, channels, chunk_timestamp_ns, quantum, speakers,
};

const SECOND: u64 = 1_000_000_000;

/// The timestamps of one batch of `frames`, anchored to `end_ts`, in chunks
/// of 512 frames as the consumer hands them out.
fn batch(clock: &mut Clock, end_ts: u64, frames: u64, rate: u32) -> Vec<u64> {
    clock.batch(end_ts);
    let mut remaining = frames;
    let mut out = Vec::new();
    while remaining > 0 {
        let chunk = remaining.min(512);
        out.push(clock.chunk(remaining, chunk as u32, rate));
        remaining -= chunk;
    }
    out
}

#[test]
fn a_chunk_starts_where_the_frames_after_it_end() {
    assert_eq!(chunk_timestamp_ns(SECOND, 48_000, 48_000), 0);
    assert_eq!(chunk_timestamp_ns(SECOND, 480, 48_000), SECOND - 10_000_000);
    assert_eq!(chunk_timestamp_ns(SECOND, 1, 44_100), SECOND - 22_675);
}

#[test]
fn an_anchor_earlier_than_its_frames_gives_0() {
    assert_eq!(chunk_timestamp_ns(1_000, 48_000, 48_000), 0);
}

#[test]
fn without_a_rate_a_chunk_starts_at_the_anchor() {
    assert_eq!(chunk_timestamp_ns(1_234, 480, 0), 1_234);
}

#[test]
fn the_chunks_of_a_batch_follow_each_other() {
    let mut clock = Clock::default();
    // 1024 frames at 48 kHz ending at 1 s: two chunks of 512.
    let chunk = 10_666_666; // 512 frames
    let first = SECOND - 21_333_333;
    assert_eq!(
        batch(&mut clock, SECOND, 1024, 48_000),
        [first, SECOND - chunk]
    );
    assert_eq!(clock.last_chunk_ts, SECOND - chunk);
    assert_eq!(clock.next_expected_ts, SECOND - chunk + chunk);
    assert!(clock.has_emitted);
    assert_eq!(clock.anchor_end_ts, SECOND);
}

#[test]
fn a_new_anchor_times_the_next_batch() {
    let mut clock = Clock::default();
    batch(&mut clock, SECOND, 480, 48_000);
    assert_eq!(
        batch(&mut clock, 2 * SECOND, 480, 48_000),
        [2 * SECOND - 10_000_000]
    );
}

/// No buffer came in between two batches: the second follows the first
/// instead of starting before the anchor again.
#[test]
fn a_stale_anchor_continues_after_the_last_chunk() {
    let mut clock = Clock::default();
    assert_eq!(
        batch(&mut clock, SECOND, 480, 48_000),
        [SECOND - 10_000_000]
    );
    assert_eq!(batch(&mut clock, SECOND, 480, 48_000), [SECOND]);
    assert!(clock.stale_anchor);
    assert_eq!(
        batch(&mut clock, SECOND, 480, 48_000),
        [SECOND + 10_000_000]
    );
}

#[test]
fn the_first_batch_is_never_stale() {
    let mut clock = Clock::default();
    clock.batch(0);
    assert!(!clock.stale_anchor);
    assert_eq!(clock.chunk(1, 1, 48_000), 0);
    clock.batch(0);
    assert!(clock.stale_anchor);
}

/// An anchor that moved less than the frames it covers would give a chunk
/// at or before the last one: it follows the last one instead.
#[test]
fn a_timestamp_never_goes_back() {
    let mut clock = Clock::default();
    batch(&mut clock, SECOND, 480, 48_000);
    let last = clock.last_chunk_ts;
    // 1 ms later, but 20 ms of frames.
    // The second chunk starts 9.3 ms before the new anchor, still before
    // where the first ended.
    let got = batch(&mut clock, SECOND + 1_000_000, 960, 48_000);
    assert_eq!(got, [SECOND, SECOND + 10_666_666]);
    assert!(got[0] > last);
}

#[test]
fn a_timestamp_equal_to_the_last_follows_it() {
    let mut clock = Clock::default();
    batch(&mut clock, SECOND, 480, 48_000);
    // An anchor 10 ms later with 20 ms of frames starts where the last did.
    assert_eq!(
        batch(&mut clock, SECOND + 10_000_000, 960, 48_000),
        [SECOND, SECOND + 666_667]
    );
}

#[test]
fn the_channels_read_are_the_negotiated_ones() {
    assert_eq!(channels(2, 2), 2);
    assert_eq!(channels(8, 1), 1);
    assert_eq!(channels(2, 0), 0);
}

#[test]
fn no_more_channels_than_configured_are_read() {
    assert_eq!(channels(2, 6), 2);
    assert_eq!(channels(1, 8), 1);
}

#[test]
fn an_unconfigured_capture_reads_up_to_libobs_channels() {
    assert_eq!(channels(0, 6), 6);
    assert_eq!(channels(0, 12), 8);
    assert_eq!(channels(9, 12), 8);
}

/// The C stores a `long` and reads it as `uint32_t`.
#[test]
fn a_negative_channel_count_reads_the_most() {
    assert_eq!(channels(2, -1), 2);
    assert_eq!(channels(0, -1), 8);
}

#[test]
fn channels_give_libobs_speaker_layouts() {
    // enum speaker_layout: UNKNOWN 0, MONO 1, STEREO 2, 2POINT1 3,
    // 4POINT0 4, 4POINT1 5, 5POINT1 6, 7POINT1 8.
    let expected = [0, 1, 2, 3, 4, 5, 6, 0, 8, 0];
    for (count, layout) in expected.into_iter().enumerate() {
        assert_eq!(speakers(count as u32), layout, "{count} channels");
    }
    assert_eq!(speakers(u32::MAX), 0);
}

#[test]
fn a_quantum_is_one_of_pipewires() {
    for value in [32, 64, 128, 256, 512, 1024] {
        assert_eq!(quantum(value), value as u32);
    }
    for value in [0, -1, 16, 99, 2048, 8192, i64::MAX, i64::MIN, 1 << 32 | 256] {
        assert_eq!(quantum(value), DEFAULT_QUANTUM, "{value}");
    }
}
