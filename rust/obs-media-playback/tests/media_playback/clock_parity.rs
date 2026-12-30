//! Tier 3: the Rust `mp_clock_*` against the original C (`clock.c.h`, built
//! as `obs_c_oracle::media_clock`). Every function is pure, so each case
//! calls both with the same values and compares what they return.
//!
//! The inputs stay where the C's signed arithmetic does not overflow, which
//! is undefined in C; Rust wraps there (Tier 1 covers it). Times are within
//! about ±73 years of nanoseconds, so sums of a few of them fit, and the
//! boundaries the C tests against (`MAX_TS_VAR`, `MAX_LAG_NS`, the 3 s step,
//! the 200 ms wait, `MAX_HOLD_NS`) are drawn on purpose.
//!
//! Where the port differs on purpose: a debug build of the C (`_DEBUG`, MSVC
//! only) asserts in `mp_clock_advance` that the clock does not step back;
//! the Rust treats that step as 0 in every build, as the C's release build
//! does. Not reachable from a release build, so not generated. A frame
//! estimate that is no number or does not fit an `int64_t` counts as 0 in the
//! Rust, where the C's conversion is undefined: the cases keep a denominator
//! and a duration whose estimate fits (Tier 1 covers the rest).

use obs_c_oracle::media_clock::{
    OracleClockWait, oracle_mp_clock_advance, oracle_mp_clock_base_pts,
    oracle_mp_clock_before_seek_target, oracle_mp_clock_cache_ts, oracle_mp_clock_can_play,
    oracle_mp_clock_duration, oracle_mp_clock_ended, oracle_mp_clock_frame_ts,
    oracle_mp_clock_frames, oracle_mp_clock_hold, oracle_mp_clock_loop_base,
    oracle_mp_clock_measured_duration, oracle_mp_clock_measured_end, oracle_mp_clock_min_pts,
    oracle_mp_clock_next_ts, oracle_mp_clock_packet_end, oracle_mp_clock_packet_ts,
    oracle_mp_clock_position_ms,
    oracle_mp_clock_preload_target, oracle_mp_clock_ready, oracle_mp_clock_seek,
    oracle_mp_clock_seek_ns, oracle_mp_clock_shift, oracle_mp_clock_wait,
};
use obs_media_playback::clock::{MAX_ADVANCE_NS, MAX_HOLD_NS, MAX_LAG_NS, MAX_TS_VAR, NO_FRAME};
use obs_media_playback::ffi::clock as rust;
use proptest::prelude::*;

/// A time that sums of up to four stay inside `i64`.
const SPAN: i64 = 1 << 61;

/// Around each limit the C compares against, so both sides of it are drawn.
fn near(limit: i64) -> impl Strategy<Value = i64> {
    (-2i64..=2).prop_map(move |d| limit + d)
}

fn time() -> impl Strategy<Value = i64> {
    prop_oneof![
        4 => -SPAN..SPAN,
        1 => -10 * MAX_HOLD_NS..10 * MAX_HOLD_NS,
        1 => Just(0),
        1 => Just(NO_FRAME),
    ]
}

/// A time that keeps clear of `i64::MAX`, for sums.
fn bounded_time() -> impl Strategy<Value = i64> {
    prop_oneof![4 => -SPAN..SPAN, 1 => -10 * MAX_HOLD_NS..10 * MAX_HOLD_NS, 1 => Just(0)]
}

/// A distance between two times, around every limit of the clock.
fn distance() -> impl Strategy<Value = i64> {
    prop_oneof![
        2 => -SPAN..SPAN,
        2 => -10 * MAX_HOLD_NS..10 * MAX_HOLD_NS,
        1 => near(0),
        1 => near(MAX_TS_VAR),
        1 => near(MAX_LAG_NS),
        1 => near(MAX_ADVANCE_NS),
        1 => near(MAX_HOLD_NS),
        1 => near(200_000_000),
        1 => near(500_000),
    ]
}

fn assert_wait(rust: rust::MpClockWait, c: OracleClockWait) {
    assert_eq!(
        (rust.next_ns, rust.play_sys_ts, rust.wait_ms, rust.timeout),
        (c.next_ns, c.play_sys_ts, c.wait_ms, c.timeout)
    );
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]

    #[test]
    fn can_play_matches_the_c(full in any::<bool>(), ready in any::<bool>(), next in bounded_time(), d in distance()) {
        let frame = next + d;
        // SAFETY: a pure C function.
        let c = unsafe { oracle_mp_clock_can_play(full, ready, frame, next) };
        prop_assert_eq!(rust::mp_clock_can_play(full, ready, frame, next), c);
    }

    #[test]
    fn frame_ts_matches_the_c(
        full in any::<bool>(),
        pts in -SPAN / 2..SPAN / 2,
        base in -SPAN / 2..SPAN / 2,
        start in -SPAN / 2..SPAN / 2,
        play in -SPAN / 2..SPAN / 2,
        sys in -SPAN / 2..SPAN / 2,
    ) {
        // Each of the five is under 2^60, so every partial sum fits.
        // SAFETY: a pure C function.
        let c = unsafe { oracle_mp_clock_frame_ts(full, pts, base, start, play, sys) };
        prop_assert_eq!(rust::mp_clock_frame_ts(full, pts, base, start, play, sys), c);
    }

    #[test]
    fn min_and_base_pts_match_the_c(v in any::<bool>(), vt in time(), a in any::<bool>(), at in time()) {
        // SAFETY: pure C functions.
        let (min, base) = unsafe {
            (oracle_mp_clock_min_pts(v, vt, a, at), oracle_mp_clock_base_pts(v, vt, a, at))
        };
        prop_assert_eq!(rust::mp_clock_min_pts(v, vt, a, at), min);
        prop_assert_eq!(rust::mp_clock_base_pts(v, vt, a, at), base);
    }

    #[test]
    fn advance_matches_the_c(next in bounded_time(), d in distance(), seek in any::<bool>()) {
        let min = next + d;
        // SAFETY: a pure C function.
        let c = unsafe { oracle_mp_clock_advance(min, next, seek) };
        prop_assert_eq!(rust::mp_clock_advance(min, next, seek), c);
    }

    #[test]
    fn advance_with_no_frame_ready_matches_the_c(next in 0..SPAN, seek in any::<bool>()) {
        // SAFETY: a pure C function.
        let c = unsafe { oracle_mp_clock_advance(NO_FRAME, next, seek) };
        prop_assert_eq!(rust::mp_clock_advance(NO_FRAME, next, seek), c);
    }

    #[test]
    fn wait_matches_the_c(
        local in any::<bool>(),
        now in 1u64 << 40..1u64 << 62,
        d in distance(),
        started in prop::bool::weighted(0.9),
        play in bounded_time(),
    ) {
        // next_ns ahead of now by d, or behind it; 0 is a clock not started.
        let next = if started { now.wrapping_add(d as u64) } else { 0 };
        // SAFETY: a pure C function.
        let c = unsafe { oracle_mp_clock_wait(local, now, next, play) };
        assert_wait(rust::mp_clock_wait(local, now, next, play), c);
    }

    #[test]
    fn hold_matches_the_c(
        next in bounded_time(),
        d in distance(),
        video in any::<bool>(),
        interval in distance(),
        frame in 0u64..1u64 << 40,
    ) {
        let base = next + d;
        // SAFETY: a pure C function.
        let c = unsafe { oracle_mp_clock_hold(base, next, video, interval, frame) };
        prop_assert_eq!(rust::mp_clock_hold(base, next, video, interval, frame), c);
    }

    #[test]
    fn loop_base_matches_the_c(base in bounded_time(), next in 0..SPAN, start in prop_oneof![
        3 => bounded_time(),
        1 => Just(NO_FRAME),
        1 => Just(0i64),
    ]) {
        // SAFETY: a pure C function.
        let c = unsafe { oracle_mp_clock_loop_base(base, next, start) };
        prop_assert_eq!(rust::mp_clock_loop_base(base, next, start), c);
    }

    #[test]
    fn shift_matches_the_c(next in prop_oneof![1 => Just(0u64), 4 => any::<u64>()], offset in any::<i64>()) {
        // SAFETY: a pure C function; unsigned arithmetic wraps in C too.
        let c = unsafe { oracle_mp_clock_shift(next, offset) };
        prop_assert_eq!(rust::mp_clock_shift(next, offset), c);
    }

    #[test]
    fn position_ms_matches_the_c(base in 0..1i64 << 52, speed in 1..=200i32, start in -SPAN..SPAN) {
        // base * speed stays under 2^60.
        // SAFETY: a pure C function.
        let c = unsafe { oracle_mp_clock_position_ms(base, speed, start) };
        prop_assert_eq!(rust::mp_clock_position_ms(base, speed, start), c);
    }

    #[test]
    fn seek_ns_matches_the_c(pos in -(1i64 << 40)..1i64 << 40, speed in -5..=200i32) {
        // pos * 100_000 stays under 2^57.
        // SAFETY: a pure C function.
        let c = unsafe { oracle_mp_clock_seek_ns(pos, speed) };
        prop_assert_eq!(rust::mp_clock_seek_ns(pos, speed), c);
    }

    #[test]
    fn seek_matches_the_c(frames in cached_frames(), pos in bounded_time(), last in distance()) {
        let pos = match pos % 3 {
            // On a frame, or next to one.
            0 => frames[pos.unsigned_abs() as usize % frames.len()].timestamp as i64 + pos % 2,
            _ => pos,
        };
        let first = &raw const frames[0].timestamp;
        let stride = size_of::<CachedFrame>();
        // SAFETY: first and stride name the timestamp of each of the frames.
        let (rust, c) = unsafe {
            (
                rust::mp_clock_seek(first, stride, frames.len(), pos, last),
                oracle_mp_clock_seek(first, stride, frames.len(), pos, last),
            )
        };
        prop_assert_eq!((rust.index, rust.next_ts), (c.index, c.next_ts));
    }

    #[test]
    fn next_ts_matches_the_c(
        next in bounded_time(),
        has_next in any::<bool>(),
        frame in 0u64..1u64 << 61,
        d in distance(),
        last in distance(),
    ) {
        let next_frame = frame.wrapping_add(d as u64);
        // SAFETY: a pure C function.
        let c = unsafe { oracle_mp_clock_next_ts(next, has_next, next_frame, frame, last) };
        prop_assert_eq!(rust::mp_clock_next_ts(next, has_next, next_frame, frame, last), c);
    }

    #[test]
    fn cache_ts_matches_the_c(decoded in prop_oneof![4 => 0u64..1u64 << 62, 1 => any::<u64>()], start in time()) {
        // SAFETY: a pure C function; the subtraction is unsigned in C too.
        let c = unsafe { oracle_mp_clock_cache_ts(decoded, start) };
        prop_assert_eq!(rust::mp_clock_cache_ts(decoded, start), c);
    }
}

/// A frame of the cache, with its timestamp between other fields as in
/// `struct obs_source_frame`.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
struct CachedFrame {
    before: [u8; 24],
    timestamp: u64,
    after: u32,
}

/// One to 40 cached frames, mostly in order and 10 to 50 ms apart.
fn cached_frames() -> impl Strategy<Value = Vec<CachedFrame>> {
    let frame = |timestamp| CachedFrame {
        before: [0xAA; 24],
        timestamp,
        after: 0x5555_5555,
    };
    prop_oneof![
        3 => (0u64..1u64 << 40, prop::collection::vec(10_000_000u64..50_000_000, 1..40)).prop_map(
            move |(start, steps)| {
                steps
                    .iter()
                    .scan(start, |t, step| {
                        let ts = *t;
                        *t += step;
                        Some(frame(ts))
                    })
                    .collect()
            }
        ),
        1 => prop::collection::vec(0u64..1u64 << 62, 1..40)
            .prop_map(move |ts| ts.into_iter().map(frame).collect()),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(1024))]

    #[test]
    fn duration_matches_the_c(header in any::<i64>(), measured in any::<i64>()) {
        // SAFETY: a pure C function.
        let c = unsafe { oracle_mp_clock_duration(header, measured) };
        prop_assert_eq!(rust::mp_clock_duration(header, measured), c);
    }

    /// The estimate stays a finite double that fits an int64_t, where the
    /// C's conversion is defined: a rate with a denominator, durations up to
    /// about 115 days. Tier 1 covers the rest.
    #[test]
    fn frames_match_the_c_where_the_estimate_is_defined(
        nb_frames in prop_oneof![
            2 => Just(0i64),
            1 => -3i64..0,
            2 => 1i64..1_000_000_000,
        ],
        duration in prop_oneof![
            4 => 0i64..10_000_000_000_000,
            1 => -10_000_000_000_000i64..0,
            1 => Just(0),
        ],
        rate_num in prop_oneof![
            4 => 0i32..=240_000,
            1 => -240_000i32..0,
            1 => Just(30_000),
        ],
        rate_den in prop_oneof![
            4 => 1i32..=100_000,
            1 => -100_000i32..0,
            1 => Just(1001),
        ],
        measured in prop_oneof![
            2 => Just(0i64),
            2 => 0i64..1_000_000_000,
            1 => any::<i64>(),
        ],
    ) {
        // SAFETY: a pure C function; |estimate| < 2^52, and rate_den != 0.
        let c = unsafe {
            oracle_mp_clock_frames(nb_frames, duration, rate_num, rate_den, measured)
        };
        prop_assert_eq!(
            rust::mp_clock_frames(nb_frames, duration, rate_num, rate_den, measured),
            c
        );
    }
}

#[test]
fn frames_match_the_c_at_common_rates() {
    // 23.976, 24, 25, 29.97, 30, 50, 59.94, 60 and 120 fps.
    let rates = [
        (24_000, 1001),
        (24, 1),
        (25, 1),
        (30_000, 1001),
        (30, 1),
        (50, 1),
        (60_000, 1001),
        (60, 1),
        (120, 1),
    ];
    // Around whole seconds and frames, where the rounding up decides.
    let durations = [
        0,
        1,
        999_999,
        1_000_000,
        1_000_001,
        41_708,
        10_010_000,
        3_600_000_000,
    ];
    for (num, den) in rates {
        for duration in durations {
            for measured in [0, 1, 1_000_000] {
                // SAFETY: a pure C function, a defined estimate.
                let c = unsafe { oracle_mp_clock_frames(0, duration, num, den, measured) };
                assert_eq!(
                    rust::mp_clock_frames(0, duration, num, den, measured),
                    c,
                    "{duration} us at {num}/{den}, {measured} measured"
                );
            }
        }
    }
}

#[test]
fn the_end_of_the_media_matches_the_c() {
    for bits in 0u8..64 {
        let b = |i: u8| bits & (1 << i) != 0;
        let (hv, ve, vr, ha, ae, ar) = (b(0), b(1), b(2), b(3), b(4), b(5));
        // SAFETY: a pure C function.
        let c = unsafe { oracle_mp_clock_ready(hv, ve, vr, ha, ae, ar) };
        assert_eq!(
            rust::mp_clock_ready(hv, ve, vr, ha, ae, ar),
            c,
            "ready {bits:06b}"
        );
        if bits < 16 {
            // SAFETY: a pure C function.
            let c = unsafe { oracle_mp_clock_ended(b(0), b(1), b(2), b(3)) };
            assert_eq!(
                rust::mp_clock_ended(b(0), b(1), b(2), b(3)),
                c,
                "ended {bits:04b}"
            );
        }
        if bits < 8 {
            // SAFETY: a pure C function.
            let c = unsafe { oracle_mp_clock_preload_target(b(0), b(1), b(2)) };
            assert_eq!(
                rust::mp_clock_preload_target(b(0), b(1), b(2)) as core::ffi::c_int,
                c,
                "preload {bits:03b}"
            );
        }
    }
}

proptest! {
    #[test]
    fn before_seek_target_matches_the_c(
        ready in any::<bool>(),
        target in time(),
        d in prop_oneof![3 => -2i64..=2, 1 => -SPAN..SPAN],
    ) {
        let next = target.wrapping_add(d);
        // SAFETY: a pure C function.
        let c = unsafe { oracle_mp_clock_before_seek_target(ready, next, target) };
        prop_assert_eq!(rust::mp_clock_before_seek_target(ready, next, target), c);
    }
}

/// `AV_NOPTS_VALUE`, which the C compares against.
const NO_PTS: i64 = i64::MIN;

/// A packet timestamp or end in a stream's time base, or none, with both
/// sides of 0.
fn packet_time() -> impl Strategy<Value = i64> {
    prop_oneof![1 => Just(NO_PTS), 1 => -2i64..=2, 4 => -SPAN..SPAN]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(1024))]

    #[test]
    fn the_duration_measurement_matches_the_c(
        pts in packet_time(),
        dts in packet_time(),
        ts in -SPAN..SPAN,
        duration in prop_oneof![1 => -2i64..=2, 1 => -SPAN..SPAN],
        is_video in any::<bool>(),
        frame_ticks in prop_oneof![1 => Just(0i64), 1 => 0..SPAN],
        end in packet_time(),
        other in prop_oneof![1 => -2i64..=2, 3 => -SPAN..SPAN],
        measured in -SPAN..SPAN,
    ) {
        // SAFETY: pure C functions.
        let c = unsafe {
            (
                oracle_mp_clock_packet_ts(pts, dts),
                oracle_mp_clock_packet_end(ts, duration, is_video, frame_ticks),
                oracle_mp_clock_measured_end(end, other),
                oracle_mp_clock_measured_duration(measured, end, other),
            )
        };
        prop_assert_eq!(rust::mp_clock_packet_ts(pts, dts), c.0);
        prop_assert_eq!(rust::mp_clock_packet_end(ts, duration, is_video, frame_ticks), c.1);
        prop_assert_eq!(rust::mp_clock_measured_end(end, other), c.2);
        prop_assert_eq!(rust::mp_clock_measured_duration(measured, end, other), c.3);
    }
}
