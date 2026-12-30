//! Tier 3: the Rust `mp_cache_cursor_*` against the original C
//! (`cursor.c.h`, built as `obs_c_oracle::media_cursor` on the original
//! clock). Each function works on the caller's struct and reads the cached
//! frames' timestamps, so each case runs a session of calls on one state on
//! both sides, over the same frames, and compares the state and every result
//! after each call.
//!
//! The values stay where the C's signed sums cannot overflow (undefined in
//! C, wrapping in the port), as in the thread: timestamps and clock values
//! from 0 to 2^40, `base_sys_ts` (the first cache's start) below every
//! later system time and `base_ts`, speeds from -10 to 400 percent. With no
//! frame left, `start_ts` and `next_pts_ns` are `INT64_MAX`, and the sums
//! stay inside the range only because of that.

use core::mem::{offset_of, size_of};

use obs_c_oracle::media_cursor::{
    CURSOR_LAYOUT_LEN, OracleCursor, OracleFrames, OracleNext, oracle_mp_cache_cursor_advance,
    oracle_mp_cache_cursor_audio_sent, oracle_mp_cache_cursor_begin_restart,
    oracle_mp_cache_cursor_ended, oracle_mp_cache_cursor_hold, oracle_mp_cache_cursor_layout,
    oracle_mp_cache_cursor_next_audio, oracle_mp_cache_cursor_next_video,
    oracle_mp_cache_cursor_reach_end, oracle_mp_cache_cursor_reset_ts,
    oracle_mp_cache_cursor_restart, oracle_mp_cache_cursor_seek, oracle_mp_cache_cursor_video_sent,
};
use obs_media_playback::cursor::{Cursor, Next, Send};
use obs_media_playback::ffi::cursor::{self as rust, MpCacheFrames};
use proptest::prelude::*;

/// A cached frame as `cache.c.h` stores it: the timestamp field inside a
/// larger struct, so the stride is not 8.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
struct Frame {
    before: u32,
    timestamp: u64,
    after: [u8; 12],
}

fn cached(timestamps: &[u64]) -> Vec<Frame> {
    timestamps
        .iter()
        .map(|&timestamp| Frame {
            before: 0xdead_beef,
            timestamp,
            after: [0xa5; 12],
        })
        .collect()
}

fn first_ts(frames: &[Frame]) -> *const u64 {
    frames
        .first()
        .map_or(core::ptr::null(), |f| &raw const f.timestamp)
}

const fn oracle(c: Cursor) -> OracleCursor {
    OracleCursor {
        cur_v_idx: c.cur_v_idx,
        cur_a_idx: c.cur_a_idx,
        next_v_idx: c.next_v_idx,
        next_a_idx: c.next_a_idx,
        next_v_ts: c.next_v_ts,
        next_a_ts: c.next_a_ts,
        final_v_duration: c.final_v_duration,
        final_a_duration: c.final_a_duration,
        last_frame_held: c.last_frame_held,
        play_sys_ts: c.play_sys_ts,
        next_pts_ns: c.next_pts_ns,
        next_ns: c.next_ns,
        start_ts: c.start_ts,
        base_ts: c.base_ts,
        seek_next_ts: c.seek_next_ts,
        eof: c.eof,
    }
}

const fn next(n: Next) -> OracleNext {
    OracleNext {
        send: n.send as u32,
        index: n.index,
        timestamp: n.timestamp,
    }
}

/// One call of the cache's thread.
#[derive(Clone, Copy, Debug)]
enum Call {
    Seek {
        pos: i64,
        media_duration: i64,
        speed: i32,
    },
    /// `mp_cache_next_video()`, then `_video_sent()` after a sent frame.
    Video {
        preload: bool,
        has_seek_cb: bool,
        request_preload: bool,
        base_sys_ts: i64,
    },
    /// `mp_cache_next_audio()`, then `_audio_sent()` after a sent segment.
    Audio {
        base_sys_ts: i64,
    },
    ResetTs {
        now: u64,
    },
    /// `mp_cache_reset()`: begin, the seek to 0, then the restart.
    Restart {
        active: bool,
        media_duration: i64,
        speed: i32,
        now: u64,
    },
    Advance,
    Ended,
    ReachEnd,
    Hold {
        frame_interval_ns: u64,
    },
}

const LIMIT: i64 = 1 << 40;
/// `base_sys_ts` is below this, every later system time at or above it.
const SYS_START: i64 = 1 << 20;

fn call() -> impl Strategy<Value = Call> {
    let speed = -10i32..=400;
    let time = SYS_START..LIMIT;
    let base_sys = 0i64..SYS_START;
    prop_oneof![
        (-1_000_000i64..200_000, 0i64..200_000, speed.clone()).prop_map(
            |(pos, media_duration, speed)| Call::Seek {
                pos,
                media_duration,
                speed
            }
        ),
        (
            any::<bool>(),
            any::<bool>(),
            any::<bool>(),
            base_sys.clone()
        )
            .prop_map(
                |(preload, has_seek_cb, request_preload, base_sys_ts)| Call::Video {
                    preload,
                    has_seek_cb,
                    request_preload,
                    base_sys_ts,
                }
            ),
        base_sys.prop_map(|base_sys_ts| Call::Audio { base_sys_ts }),
        time.clone()
            .prop_map(|now| Call::ResetTs { now: now as u64 }),
        (any::<bool>(), -10i64..200_000, speed, time).prop_map(
            |(active, media_duration, speed, now)| Call::Restart {
                active,
                media_duration,
                speed,
                now: now as u64,
            }
        ),
        Just(Call::Advance),
        Just(Call::Ended),
        Just(Call::ReachEnd),
        (0u64..100_000_000).prop_map(|frame_interval_ns| Call::Hold { frame_interval_ns }),
    ]
}

/// Sorted cached timestamps, up to 200 ms apart, below 1 s: the media's
/// first 0 to 6 frames.
fn timestamps() -> impl Strategy<Value = Vec<u64>> {
    prop::collection::vec(0u64..200_000_000, 0..6).prop_map(|steps| {
        let mut ts = 0;
        steps
            .into_iter()
            .map(|step| {
                ts += step;
                ts
            })
            .collect()
    })
}

/// A cursor whose indices are inside the frames (`cur <= next <= count`).
fn cursor(v_count: usize, a_count: usize) -> impl Strategy<Value = Cursor> {
    let index = |count: usize| {
        (0..=count).prop_flat_map(|next| (0..=next).prop_map(move |cur| (cur, next)))
    };
    let ts = 0i64..LIMIT;
    // 0: the clock has not started; a restart while playing starts it.
    let play_sys_ts = prop_oneof![Just(0i64), SYS_START..LIMIT];
    (
        index(v_count),
        index(a_count),
        (ts.clone(), ts.clone()),
        (0i64..1_000_000_000, 0i64..1_000_000_000),
        any::<bool>(),
        (
            play_sys_ts,
            ts.clone(),
            0u64..LIMIT as u64,
            ts,
            SYS_START..LIMIT,
        ),
        (any::<bool>(), any::<bool>()),
    )
        .prop_map(
            |(
                (cur_v_idx, next_v_idx),
                (cur_a_idx, next_a_idx),
                (next_v_ts, next_a_ts),
                (final_v_duration, final_a_duration),
                last_frame_held,
                (play_sys_ts, next_pts_ns, next_ns, start_ts, base_ts),
                (seek_next_ts, eof),
            )| Cursor {
                cur_v_idx,
                cur_a_idx,
                next_v_idx,
                next_a_idx,
                next_v_ts,
                next_a_ts,
                final_v_duration,
                final_a_duration,
                last_frame_held,
                play_sys_ts,
                next_pts_ns,
                next_ns,
                start_ts,
                base_ts,
                seek_next_ts,
                eof,
            },
        )
}

/// One call on both sides: the results to compare, the Rust's first.
///
/// # Safety
///
/// Both cursors are live, the frames outlive the call, and the cursors'
/// indices are inside the frames (`cur <= next <= count`, which the
/// generators and the functions keep).
unsafe fn run_both(
    call: Call,
    o: *mut Cursor,
    of: *const MpCacheFrames,
    t: *mut OracleCursor,
    tf: *const OracleFrames,
) -> (Vec<i128>, Vec<i128>) {
    // SAFETY: the caller's contract; a frame is marked sent only after
    // MP_CACHE_SEND_FRAME.
    unsafe {
        match call {
            Call::Seek {
                pos,
                media_duration,
                speed,
            } => (
                vec![rust::mp_cache_cursor_seek(o, of, pos, media_duration, speed).into()],
                vec![oracle_mp_cache_cursor_seek(t, tf, pos, media_duration, speed).into()],
            ),
            Call::Video {
                preload,
                has_seek_cb,
                request_preload,
                base_sys_ts,
            } => {
                let r = rust::mp_cache_cursor_next_video(
                    o,
                    of,
                    preload,
                    has_seek_cb,
                    request_preload,
                    base_sys_ts,
                );
                let c = oracle_mp_cache_cursor_next_video(
                    t,
                    tf,
                    preload,
                    has_seek_cb,
                    request_preload,
                    base_sys_ts,
                );
                if r.send == Send::Frame {
                    rust::mp_cache_cursor_video_sent(o, of);
                    oracle_mp_cache_cursor_video_sent(t, tf);
                }
                (fields(next(r)), fields(c))
            }
            Call::Audio { base_sys_ts } => {
                let r = rust::mp_cache_cursor_next_audio(o, of, base_sys_ts);
                let c = oracle_mp_cache_cursor_next_audio(t, tf, base_sys_ts);
                if r.send == Send::Frame {
                    rust::mp_cache_cursor_audio_sent(o, of);
                    oracle_mp_cache_cursor_audio_sent(t, tf);
                }
                (fields(next(r)), fields(c))
            }
            Call::ResetTs { now } => {
                rust::mp_cache_cursor_reset_ts(o, of, now);
                oracle_mp_cache_cursor_reset_ts(t, tf, now);
                (vec![], vec![])
            }
            Call::Restart {
                active,
                media_duration,
                speed,
                now,
            } => {
                let ro = rust::mp_cache_cursor_begin_restart(o, of);
                let co = oracle_mp_cache_cursor_begin_restart(t, tf);
                let rs = rust::mp_cache_cursor_seek(o, of, 0, media_duration, speed);
                let cs = oracle_mp_cache_cursor_seek(t, tf, 0, media_duration, speed);
                rust::mp_cache_cursor_restart(o, of, active, ro, now);
                oracle_mp_cache_cursor_restart(t, tf, active, co, now);
                (vec![ro.into(), rs.into()], vec![co.into(), cs.into()])
            }
            Call::Advance => {
                rust::mp_cache_cursor_advance(o, of);
                oracle_mp_cache_cursor_advance(t, tf);
                (vec![], vec![])
            }
            Call::Ended => (
                vec![rust::mp_cache_cursor_ended(o, of).into()],
                vec![oracle_mp_cache_cursor_ended(t, tf).into()],
            ),
            Call::ReachEnd => (
                vec![rust::mp_cache_cursor_reach_end(o, of).into()],
                vec![oracle_mp_cache_cursor_reach_end(t, tf).into()],
            ),
            Call::Hold { frame_interval_ns } => {
                rust::mp_cache_cursor_hold(o, frame_interval_ns);
                oracle_mp_cache_cursor_hold(t, frame_interval_ns);
                (vec![], vec![])
            }
        }
    }
}

fn fields(n: OracleNext) -> Vec<i128> {
    vec![n.send.into(), n.index as i128, n.timestamp.into()]
}

/// Runs `calls` from `state` on both sides over the same frames, and
/// compares after each call.
fn session(
    has_video: bool,
    video: &[u64],
    has_audio: bool,
    audio: &[u64],
    state: Cursor,
    calls: &[Call],
) {
    let v = cached(video);
    let a = cached(audio);
    let ours_f = MpCacheFrames {
        has_video,
        v_timestamps: first_ts(&v),
        v_stride: size_of::<Frame>(),
        v_count: v.len(),
        has_audio,
        a_timestamps: first_ts(&a),
        a_stride: size_of::<Frame>(),
        a_count: a.len(),
    };
    let theirs_f = OracleFrames {
        has_video,
        v_timestamps: ours_f.v_timestamps,
        v_stride: ours_f.v_stride,
        v_count: ours_f.v_count,
        has_audio,
        a_timestamps: ours_f.a_timestamps,
        a_stride: ours_f.a_stride,
        a_count: ours_f.a_count,
    };
    let mut ours = state;
    let mut theirs = oracle(state);
    let (o, t) = (&raw mut ours, &raw mut theirs);
    let (of, tf) = (&raw const ours_f, &raw const theirs_f);

    for (step, &call) in calls.iter().enumerate() {
        // SAFETY: both cursors are live, the frames outlive the calls, the
        // indices stay inside them (the generators and the functions keep
        // cur <= next <= count), and a frame is marked sent only after
        // MP_CACHE_SEND_FRAME.
        // SAFETY: both cursors are live, the frames outlive the calls and
        // the indices stay inside them.
        let (r, c) = unsafe { run_both(call, o, of, t, tf) };
        assert_eq!(r, c, "step {step}: {call:?} from {state:?}");
        assert_eq!(oracle(ours), theirs, "step {step}: {call:?} from {state:?}");
    }
}

#[test]
fn the_structs_have_the_c_layout() {
    let mut c = [0usize; CURSOR_LAYOUT_LEN];
    // SAFETY: writes CURSOR_LAYOUT_LEN values.
    unsafe { oracle_mp_cache_cursor_layout(&raw mut c) };
    let ours = [
        size_of::<Cursor>(),
        offset_of!(Cursor, cur_v_idx),
        offset_of!(Cursor, cur_a_idx),
        offset_of!(Cursor, next_v_idx),
        offset_of!(Cursor, next_a_idx),
        offset_of!(Cursor, next_v_ts),
        offset_of!(Cursor, next_a_ts),
        offset_of!(Cursor, final_v_duration),
        offset_of!(Cursor, final_a_duration),
        offset_of!(Cursor, last_frame_held),
        offset_of!(Cursor, play_sys_ts),
        offset_of!(Cursor, next_pts_ns),
        offset_of!(Cursor, next_ns),
        offset_of!(Cursor, start_ts),
        offset_of!(Cursor, base_ts),
        offset_of!(Cursor, seek_next_ts),
        offset_of!(Cursor, eof),
        size_of::<MpCacheFrames>(),
        offset_of!(MpCacheFrames, has_video),
        offset_of!(MpCacheFrames, v_timestamps),
        offset_of!(MpCacheFrames, v_stride),
        offset_of!(MpCacheFrames, v_count),
        offset_of!(MpCacheFrames, has_audio),
        offset_of!(MpCacheFrames, a_timestamps),
        offset_of!(MpCacheFrames, a_stride),
        offset_of!(MpCacheFrames, a_count),
        size_of::<Send>(),
        size_of::<Next>(),
        offset_of!(Next, send),
        offset_of!(Next, index),
        offset_of!(Next, timestamp),
    ];
    assert_eq!(ours, c);
}

#[test]
fn the_sends_have_the_c_values() {
    // A frame of each kind from the same cursor: the C enum's values.
    let v = cached(&[0, 10]);
    let f = MpCacheFrames {
        has_video: true,
        v_timestamps: first_ts(&v),
        v_stride: size_of::<Frame>(),
        v_count: v.len(),
        has_audio: false,
        a_timestamps: core::ptr::null(),
        a_stride: 0,
        a_count: 0,
    };
    let tf = OracleFrames {
        has_video: true,
        v_timestamps: f.v_timestamps,
        v_stride: f.v_stride,
        v_count: f.v_count,
        has_audio: false,
        a_timestamps: core::ptr::null(),
        a_stride: 0,
        a_count: 0,
    };
    for (preload, seek_next_ts, has_seek_cb, request_preload, send) in [
        (false, false, false, false, Send::Frame),
        (true, true, true, false, Send::Seek),
        (true, false, false, false, Send::Preload),
        (true, false, false, true, Send::None),
    ] {
        let mut ours = Cursor {
            seek_next_ts,
            ..Cursor::default()
        };
        let mut theirs = oracle(ours);
        // SAFETY: live cursors and frames.
        let (r, c) = unsafe {
            (
                rust::mp_cache_cursor_next_video(
                    &raw mut ours,
                    &raw const f,
                    preload,
                    has_seek_cb,
                    request_preload,
                    0,
                ),
                oracle_mp_cache_cursor_next_video(
                    &raw mut theirs,
                    &raw const tf,
                    preload,
                    has_seek_cb,
                    request_preload,
                    0,
                ),
            )
        };
        assert_eq!(r.send, send);
        assert_eq!(next(r), c);
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(1024))]

    #[test]
    fn a_session_matches_the_c(
        (has_video, video, has_audio, audio, state) in (
            any::<bool>(), timestamps(), any::<bool>(), timestamps()
        ).prop_flat_map(|(hv, v, ha, a)| {
            let state = cursor(v.len(), a.len());
            (Just(hv), Just(v), Just(ha), Just(a), state)
        }),
        calls in prop::collection::vec(call(), 1..40),
    ) {
        session(has_video, &video, has_audio, &audio, state, &calls);
    }
}

#[test]
fn a_looping_playback_matches_the_c() {
    // Two passes of a short clip with video and audio, turn by turn, as the
    // thread runs it.
    let video = [0, 33_333_333, 66_666_667];
    let audio = [0, 21_333_333, 42_666_667, 64_000_000];
    let state = Cursor {
        final_v_duration: 33_333_333,
        final_a_duration: 21_333_333,
        ..Cursor::default()
    };
    let mut calls = vec![Call::Restart {
        active: false,
        media_duration: 100_000,
        speed: 100,
        now: 1_000,
    }];
    for pass in 0..2 {
        for _ in 0..8 {
            calls.extend([
                Call::Video {
                    preload: false,
                    has_seek_cb: true,
                    request_preload: false,
                    base_sys_ts: 500,
                },
                Call::Audio { base_sys_ts: 500 },
                Call::ReachEnd,
                Call::Ended,
                Call::Advance,
            ]);
        }
        calls.push(Call::Hold {
            frame_interval_ns: 16_666_667,
        });
        calls.push(Call::Restart {
            active: pass == 0,
            media_duration: 100_000,
            speed: 100,
            now: 2_000,
        });
    }
    session(true, &video, true, &audio, state, &calls);
}
