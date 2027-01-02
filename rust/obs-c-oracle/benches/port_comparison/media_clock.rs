//! `shared/media-playback/media-playback/clock.c.h`: the clock work of the
//! media thread for one second of 60 fps video with 48 kHz audio in 1024
//! sample frames, as `mp_media_thread` does it per pass: the wait, both
//! frame gates and timestamps, the next frame and the step of the clock.

use criterion::Criterion;
use obs_c_oracle::media_clock::{
    oracle_mp_clock_advance, oracle_mp_clock_can_play, oracle_mp_clock_frame_ts,
    oracle_mp_clock_min_pts, oracle_mp_clock_wait,
};
use obs_media_playback::ffi::clock as rust;

const VIDEO_NS: i64 = 1_000_000_000 / 60;
const AUDIO_NS: i64 = 1_024 * 1_000_000_000 / 48_000;
const PASSES: usize = 107;

/// `clock.h` of one side.
struct Side {
    wait: fn(bool, u64, u64, i64) -> (u64, i64, u32),
    can_play: fn(bool, bool, i64, i64) -> bool,
    frame_ts: fn(bool, i64, i64, i64, i64, i64) -> u64,
    min_pts: fn(bool, i64, bool, i64) -> i64,
    advance: fn(i64, i64, bool) -> u64,
}

fn second(side: &Side) -> u64 {
    let (mut next_ns, mut play_sys_ts, mut next_pts_ns) = (0u64, 7_000_000_000i64, 0i64);
    let (mut v_pts, mut a_pts) = (0i64, 0i64);
    let mut sum = 0u64;
    for pass in 0..PASSES {
        // Every frame is due: now is the clock itself, after the first pass.
        let now = if pass == 0 { 9_000_000_000 } else { next_ns };
        let (next, play, wait_ms) = (side.wait)(true, now, next_ns, play_sys_ts);
        (next_ns, play_sys_ts) = (next, play);
        sum = sum.wrapping_add(u64::from(wait_ms));
        if (side.can_play)(false, true, v_pts, next_pts_ns) {
            sum = sum.wrapping_add((side.frame_ts)(
                false,
                v_pts,
                0,
                0,
                play_sys_ts,
                7_000_000_000,
            ));
            v_pts += VIDEO_NS;
        }
        if (side.can_play)(false, true, a_pts, next_pts_ns) {
            sum = sum.wrapping_add((side.frame_ts)(
                false,
                a_pts,
                0,
                0,
                play_sys_ts,
                7_000_000_000,
            ));
            a_pts += AUDIO_NS;
        }
        let min = (side.min_pts)(true, v_pts, true, a_pts);
        next_ns = next_ns.wrapping_add((side.advance)(min, next_pts_ns, false));
        next_pts_ns = min;
    }
    sum.wrapping_add(next_ns)
}

pub fn benchmarks(criterion: &mut Criterion) {
    let ported = Side {
        wait: |local, now, next, play| {
            let w = rust::mp_clock_wait(local, now, next, play);
            (w.next_ns, w.play_sys_ts, w.wait_ms)
        },
        can_play: |full, ready, pts, next| rust::mp_clock_can_play(full, ready, pts, next),
        frame_ts: |full, pts, base, start, play, sys| {
            rust::mp_clock_frame_ts(full, pts, base, start, play, sys)
        },
        min_pts: |v, vt, a, at| rust::mp_clock_min_pts(v, vt, a, at),
        advance: |min, next, seek| rust::mp_clock_advance(min, next, seek),
    };
    let original = Side {
        wait: |local, now, next, play| {
            // SAFETY: a pure C function.
            let w = unsafe { oracle_mp_clock_wait(local, now, next, play) };
            (w.next_ns, w.play_sys_ts, w.wait_ms)
        },
        // SAFETY: a pure C function.
        can_play: |full, ready, pts, next| unsafe {
            oracle_mp_clock_can_play(full, ready, pts, next)
        },
        // SAFETY: a pure C function.
        frame_ts: |full, pts, base, start, play, sys| unsafe {
            oracle_mp_clock_frame_ts(full, pts, base, start, play, sys)
        },
        // SAFETY: a pure C function.
        min_pts: |v, vt, a, at| unsafe { oracle_mp_clock_min_pts(v, vt, a, at) },
        // SAFETY: a pure C function.
        advance: |min, next, seek| unsafe { oracle_mp_clock_advance(min, next, seek) },
    };
    super::pair(
        criterion,
        "media_clock/60fps_second",
        || second(&ported),
        || second(&original),
    );
}
