//! Tier 3: the Rust `mp_control_*` against the original C (`control.c.h`,
//! built as `obs_c_oracle::media_control`). Each function works on the
//! caller's struct only, so each case runs both on the same state and
//! compares the state and the result after the call.
//!
//! The state runs over every combination of its ten flags, with seek
//! positions at zero, both signs and the edge of the C's range. The seek
//! runs over positions whose `* 1000` fits an `int64_t`: past it the C is
//! undefined and the port wraps (Tier 1 covers that).

use core::mem::{offset_of, size_of};

use obs_c_oracle::media_control::{
    CONTROL_LAYOUT_LEN, OracleControl, OracleReset, OracleTurn, oracle_mp_control_begin_reset,
    oracle_mp_control_end, oracle_mp_control_interrupted, oracle_mp_control_kill,
    oracle_mp_control_layout, oracle_mp_control_play, oracle_mp_control_play_pause,
    oracle_mp_control_preload_frame, oracle_mp_control_seek, oracle_mp_control_stop,
    oracle_mp_control_stop_superseded, oracle_mp_control_take,
};
use obs_media_playback::control::{Action, Control, Reset, Turn};
use obs_media_playback::ffi::control as rust;

const SEEK_POSITIONS: [i64; 5] = [0, 1, -1, i64::MAX / 1000, i64::MIN / 1000];

/// Every state of the ten flags, with each seek position.
fn states() -> impl Iterator<Item = Control> {
    (0u32..1 << 10).flat_map(|bits| {
        SEEK_POSITIONS.map(move |seek_pos| {
            let bit = |i: u32| bits & (1 << i) != 0;
            Control {
                active: bit(0),
                stopping: bit(1),
                looping: bit(2),
                reconnecting: bit(3),
                pause: bit(4),
                reset: bit(5),
                kill: bit(6),
                preload_frame: bit(7),
                reset_ts: bit(8),
                seek: bit(9),
                seek_pos: seek_pos * 1000,
            }
        })
    })
}

const fn oracle(c: Control) -> OracleControl {
    OracleControl {
        active: c.active,
        stopping: c.stopping,
        looping: c.looping,
        reconnecting: c.reconnecting,
        pause: c.pause,
        reset: c.reset,
        kill: c.kill,
        preload_frame: c.preload_frame,
        reset_ts: c.reset_ts,
        seek: c.seek,
        seek_pos: c.seek_pos,
    }
}

fn turn(t: Turn) -> OracleTurn {
    OracleTurn {
        action: t.action as u32,
        preload_frame: t.preload_frame,
        pause: t.pause,
        seek_pos: t.seek_pos,
    }
}

const fn reset(r: Reset) -> OracleReset {
    OracleReset {
        stopping: r.stopping,
        active: r.active,
    }
}

/// Runs one call on a copy of `state` on each side and compares the state
/// and the result after it.
fn check<R: PartialEq + core::fmt::Debug>(
    name: &str,
    state: Control,
    rust_call: impl FnOnce(*mut Control) -> R,
    c_call: impl FnOnce(*mut OracleControl) -> R,
) {
    let mut ours = state;
    let mut theirs = oracle(state);
    let rust_result = rust_call(&raw mut ours);
    let c_result = c_call(&raw mut theirs);
    assert_eq!(rust_result, c_result, "{name} on {state:?}");
    assert_eq!(oracle(ours), theirs, "{name} on {state:?}");
}

#[test]
fn the_structs_have_the_c_layout() {
    let mut c = [0usize; CONTROL_LAYOUT_LEN];
    // SAFETY: writes CONTROL_LAYOUT_LEN values.
    unsafe { oracle_mp_control_layout(&raw mut c) };
    let ours = [
        size_of::<Control>(),
        offset_of!(Control, active),
        offset_of!(Control, stopping),
        offset_of!(Control, looping),
        offset_of!(Control, reconnecting),
        offset_of!(Control, pause),
        offset_of!(Control, reset),
        offset_of!(Control, kill),
        offset_of!(Control, preload_frame),
        offset_of!(Control, reset_ts),
        offset_of!(Control, seek),
        offset_of!(Control, seek_pos),
        size_of::<Turn>(),
        offset_of!(Turn, action),
        offset_of!(Turn, preload_frame),
        offset_of!(Turn, pause),
        offset_of!(Turn, seek_pos),
        size_of::<Reset>(),
        offset_of!(Reset, stopping),
        offset_of!(Reset, active),
    ];
    assert_eq!(ours, c);
    assert_eq!(size_of::<Action>(), 4, "a C enum");
}

#[test]
fn the_actions_have_the_c_values() {
    let actions = [
        (
            Control {
                kill: true,
                ..Control::default()
            },
            Action::Kill,
            0,
        ),
        (
            Control {
                reset: true,
                ..Control::default()
            },
            Action::Reset,
            1,
        ),
        (
            Control {
                seek: true,
                ..Control::default()
            },
            Action::Seek,
            2,
        ),
        (
            Control {
                reset_ts: true,
                ..Control::default()
            },
            Action::ResetTime,
            3,
        ),
        (
            Control {
                pause: true,
                ..Control::default()
            },
            Action::Pause,
            4,
        ),
        (Control::default(), Action::Run, 5),
    ];
    for (state, action, value) in actions {
        let mut theirs = oracle(state);
        // SAFETY: a live struct, this thread only.
        let c = unsafe { oracle_mp_control_take(&raw mut theirs) };
        assert_eq!(c.action, value, "{action:?}");
        assert_eq!(action as u32, value, "{action:?}");
    }
}

#[test]
fn play_matches_the_c_in_every_state() {
    for state in states() {
        for (looping, reconnecting) in [(false, false), (false, true), (true, false), (true, true)]
        {
            check(
                "play",
                state,
                // SAFETY: a live struct, this thread only.
                |c| unsafe { rust::mp_control_play(c, looping, reconnecting) },
                // SAFETY: a live struct, this thread only.
                |c| unsafe { oracle_mp_control_play(c, looping, reconnecting) },
            );
        }
    }
}

#[test]
fn stop_matches_the_c_in_every_state() {
    for state in states() {
        check(
            "stop",
            state,
            // SAFETY: a live struct, this thread only.
            |c| unsafe { rust::mp_control_stop(c) },
            // SAFETY: a live struct, this thread only.
            |c| unsafe { oracle_mp_control_stop(c) },
        );
    }
}

#[test]
fn play_pause_matches_the_c_in_every_state() {
    for state in states() {
        for pause in [false, true] {
            check(
                "play_pause",
                state,
                // SAFETY: a live struct, this thread only.
                |c| unsafe { rust::mp_control_play_pause(c, pause) },
                // SAFETY: a live struct, this thread only.
                |c| unsafe { oracle_mp_control_play_pause(c, pause) },
            );
        }
    }
}

#[test]
fn seek_matches_the_c_in_every_state() {
    for state in states() {
        for pos_ms in SEEK_POSITIONS.into_iter().chain([1_500, -2_000]) {
            check(
                "seek",
                state,
                // SAFETY: a live struct, this thread only.
                |c| unsafe { rust::mp_control_seek(c, pos_ms) },
                // SAFETY: a live struct, this thread only.
                |c| unsafe { oracle_mp_control_seek(c, pos_ms) },
            );
        }
    }
}

#[test]
fn preload_and_kill_match_the_c_in_every_state() {
    for state in states() {
        check(
            "preload_frame",
            state,
            // SAFETY: a live struct, this thread only.
            |c| unsafe { rust::mp_control_preload_frame(c) },
            // SAFETY: a live struct, this thread only.
            |c| unsafe { oracle_mp_control_preload_frame(c) },
        );
        check(
            "kill",
            state,
            // SAFETY: a live struct, this thread only.
            |c| unsafe { rust::mp_control_kill(c) },
            // SAFETY: a live struct, this thread only.
            |c| unsafe { oracle_mp_control_kill(c) },
        );
    }
}

#[test]
fn a_turn_matches_the_c_in_every_state() {
    for state in states() {
        check(
            "take",
            state,
            // SAFETY: a live struct, this thread only.
            |c| turn(unsafe { rust::mp_control_take(c) }),
            // SAFETY: a live struct, this thread only.
            |c| unsafe { oracle_mp_control_take(c) },
        );
    }
}

#[test]
fn a_reset_matches_the_c_in_every_state() {
    for state in states() {
        check(
            "begin_reset",
            state,
            // SAFETY: a live struct, this thread only.
            |c| reset(unsafe { rust::mp_control_begin_reset(c) }),
            // SAFETY: a live struct, this thread only.
            |c| unsafe { oracle_mp_control_begin_reset(c) },
        );
        check(
            "stop_superseded",
            state,
            // SAFETY: a live struct, this thread only.
            |c| unsafe { rust::mp_control_stop_superseded(c) },
            // SAFETY: a live struct, this thread only.
            |c| unsafe { oracle_mp_control_stop_superseded(c) },
        );
    }
}

#[test]
fn the_end_and_the_interrupt_match_the_c_in_every_state() {
    for state in states() {
        check(
            "end",
            state,
            // SAFETY: a live struct, this thread only.
            |c| unsafe { rust::mp_control_end(c) },
            // SAFETY: a live struct, this thread only.
            |c| unsafe { oracle_mp_control_end(c) },
        );
        check(
            "interrupted",
            state,
            // SAFETY: a live struct, this thread only.
            |c| unsafe { rust::mp_control_interrupted(c) },
            // SAFETY: a live struct, this thread only.
            |c| unsafe { oracle_mp_control_interrupted(c) },
        );
    }
}

#[test]
fn a_session_of_requests_and_turns_matches_the_c() {
    // play, seek, pause, unpause, stop, play: the thread's turns between.
    let mut ours = Control::default();
    let mut theirs = OracleControl::default();
    let ours_p = &raw mut ours;
    let theirs_p = &raw mut theirs;
    // SAFETY: both structs are live and only this thread uses them.
    unsafe {
        rust::mp_control_play(ours_p, true, false);
        oracle_mp_control_play(theirs_p, true, false);
        rust::mp_control_seek(ours_p, 3_000);
        oracle_mp_control_seek(theirs_p, 3_000);
        assert_eq!(
            turn(rust::mp_control_take(ours_p)),
            oracle_mp_control_take(theirs_p)
        );
        rust::mp_control_play_pause(ours_p, true);
        oracle_mp_control_play_pause(theirs_p, true);
        assert_eq!(
            turn(rust::mp_control_take(ours_p)),
            oracle_mp_control_take(theirs_p)
        );
        rust::mp_control_play_pause(ours_p, false);
        oracle_mp_control_play_pause(theirs_p, false);
        assert_eq!(
            turn(rust::mp_control_take(ours_p)),
            oracle_mp_control_take(theirs_p)
        );
        rust::mp_control_stop(ours_p);
        oracle_mp_control_stop(theirs_p);
        rust::mp_control_play(ours_p, false, false);
        oracle_mp_control_play(theirs_p, false, false);
        assert_eq!(
            turn(rust::mp_control_take(ours_p)),
            oracle_mp_control_take(theirs_p)
        );
        assert_eq!(
            reset(rust::mp_control_begin_reset(ours_p)),
            oracle_mp_control_begin_reset(theirs_p)
        );
        assert_eq!(
            rust::mp_control_stop_superseded(ours_p),
            oracle_mp_control_stop_superseded(theirs_p)
        );
    }
    assert_eq!(oracle(ours), theirs);
}
