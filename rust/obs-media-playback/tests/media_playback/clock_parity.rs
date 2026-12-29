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
//! does. Not reachable from a release build, so not generated.

use obs_c_oracle::media_clock::{
    OracleClockWait, oracle_mp_clock_advance, oracle_mp_clock_base_pts, oracle_mp_clock_can_play,
    oracle_mp_clock_frame_ts, oracle_mp_clock_hold, oracle_mp_clock_loop_base,
    oracle_mp_clock_min_pts, oracle_mp_clock_position_ms, oracle_mp_clock_shift,
    oracle_mp_clock_wait,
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
}
