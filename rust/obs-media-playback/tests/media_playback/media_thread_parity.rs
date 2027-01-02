//! Tier 3: the Rust `mp_media_thread_run()`, `_reset()` and `_eof()` against
//! the original C loop (`media-thread.c.h`, built as
//! `obs_c_oracle::media_media_thread`). The loop touches the media only
//! through its `struct mp_media_host`, so each case gives both loops the same
//! scripted media through the same C table and compares the result and
//! every step they called, in order.

use std::collections::VecDeque;

use core::mem::{offset_of, size_of};

use obs_c_oracle::media_media_thread::{
    MEDIA_THREAD_LAYOUT_LEN, oracle_mp_media_thread_eof, oracle_mp_media_thread_layout,
    oracle_mp_media_thread_reset, oracle_mp_media_thread_run,
};
use obs_media_playback::control::{Action, Reset, Turn};
use obs_media_playback::ffi::media_thread::{
    MpMediaHost, mp_media_thread_eof, mp_media_thread_reset, mp_media_thread_run,
};
use obs_media_playback::media_thread::{Facts, State};
use proptest::prelude::*;

use super::media_thread::{Call, Script, c_table};

type Entry = unsafe extern "C" fn(*const MpMediaHost) -> bool;
type OracleEntry = unsafe extern "C" fn(*const core::ffi::c_void) -> bool;

/// Runs `script` through the Rust entry and through the C one.
fn both(
    script: &Script,
    ours: Entry,
    theirs: OracleEntry,
) -> ((bool, Vec<Call>), (bool, Vec<Call>)) {
    let mut rust = script.clone();
    let table = c_table(&mut rust);
    // SAFETY: every pointer is set and `rust` outlives the call.
    let ok = unsafe { ours(&raw const table) };
    let rust = (ok, rust.log);

    let mut c = script.clone();
    let table = c_table(&mut c);
    // SAFETY: the same table; the oracle's layout matches (see below).
    let ok = unsafe { theirs((&raw const table).cast()) };
    (rust, (ok, c.log))
}

fn both_run(script: &Script) -> ((bool, Vec<Call>), (bool, Vec<Call>)) {
    both(script, mp_media_thread_run, oracle_mp_media_thread_run)
}

#[test]
fn the_structs_have_the_c_layout() {
    let mut c = [0usize; MEDIA_THREAD_LAYOUT_LEN];
    // SAFETY: writes MEDIA_THREAD_LAYOUT_LEN values.
    unsafe { oracle_mp_media_thread_layout(&raw mut c) };
    let ours = [
        size_of::<Facts>(),
        offset_of!(Facts, has_video),
        offset_of!(Facts, has_audio),
        offset_of!(Facts, is_local_file),
        offset_of!(Facts, has_preload_cb),
        offset_of!(Facts, has_stop_cb),
        offset_of!(Facts, start_time),
        size_of::<State>(),
        offset_of!(State, active),
        offset_of!(State, pause),
        size_of::<MpMediaHost>(),
        offset_of!(MpMediaHost, opaque),
        offset_of!(MpMediaHost, facts),
        offset_of!(MpMediaHost, state),
        offset_of!(MpMediaHost, wait),
        offset_of!(MpMediaHost, sleep),
        offset_of!(MpMediaHost, take),
        offset_of!(MpMediaHost, reset_ts),
        offset_of!(MpMediaHost, seek_to),
        offset_of!(MpMediaHost, seek_next_ts),
        offset_of!(MpMediaHost, due_now),
        offset_of!(MpMediaHost, preload_ready),
        offset_of!(MpMediaHost, send_preload_frame),
        offset_of!(MpMediaHost, next_video),
        offset_of!(MpMediaHost, next_audio),
        offset_of!(MpMediaHost, prepare),
        offset_of!(MpMediaHost, ended),
        offset_of!(MpMediaHost, held),
        offset_of!(MpMediaHost, set_held),
        offset_of!(MpMediaHost, looping),
        offset_of!(MpMediaHost, hold),
        offset_of!(MpMediaHost, end),
        offset_of!(MpMediaHost, begin_reset),
        offset_of!(MpMediaHost, take_reset),
        offset_of!(MpMediaHost, restart_clock),
        offset_of!(MpMediaHost, clear_pause),
        offset_of!(MpMediaHost, stop_superseded),
        offset_of!(MpMediaHost, report_stop),
        offset_of!(MpMediaHost, advance),
    ];
    assert_eq!(ours, c);
}

#[test]
fn failed_first_frames_match_the_c() {
    let script = Script {
        prepares: [false].into(),
        ..Script::default()
    };
    let (rust, c) = both_run(&script);
    assert_eq!(rust, c);
    assert!(!c.0);
}

#[test]
fn the_end_and_reset_match_the_c() {
    let script = Script {
        facts: Facts {
            has_video: true,
            has_audio: true,
            is_local_file: true,
            has_preload_cb: true,
            has_stop_cb: true,
            start_time: 40_000,
        },
        resets: [
            Reset {
                stopping: false,
                active: true,
            },
            Reset {
                stopping: true,
                active: false,
            },
        ]
        .into(),
        states: [State {
            active: true,
            pause: false,
        }; 2]
            .into(),
        turns: [Turn {
            action: Action::Run,
            ..Turn::default()
        }; 2]
            .into(),
        endeds: [true; 3].into(),
        offsets: [0, -5].into(),
        ..Script::default()
    };
    let (rust, c) = both_run(&script);
    assert_eq!(rust, c);
    assert!(c.1.contains(&Call::Hold));
    assert!(c.1.contains(&Call::ReportStop));
}

fn action() -> impl Strategy<Value = Action> {
    prop_oneof![
        1 => Just(Action::Kill),
        3 => Just(Action::Reset),
        3 => Just(Action::Seek),
        2 => Just(Action::ResetTime),
        2 => Just(Action::Pause),
        8 => Just(Action::Run),
    ]
}

/// A media position in microseconds; start_time + seek_pos stays in range,
/// as the C adds them without a check.
fn position() -> impl Strategy<Value = i64> {
    -(1_i64 << 50)..(1_i64 << 50)
}

fn turn() -> impl Strategy<Value = Turn> {
    (action(), any::<bool>(), any::<bool>(), position()).prop_map(
        |(action, preload_frame, pause, seek_pos)| Turn {
            action,
            preload_frame,
            pause,
            seek_pos,
        },
    )
}

fn facts() -> impl Strategy<Value = Facts> {
    (any::<[bool; 5]>(), position()).prop_map(|(b, start_time)| Facts {
        has_video: b[0],
        has_audio: b[1],
        is_local_file: b[2],
        has_preload_cb: b[3],
        has_stop_cb: b[4],
        start_time,
    })
}

fn bools() -> impl Strategy<Value = Vec<bool>> {
    prop::collection::vec(any::<bool>(), 0..40)
}

/// A scripted media: its facts, then the answers of each step in order.
fn script() -> impl Strategy<Value = Script> {
    (
        facts(),
        prop::collection::vec(any::<(bool, bool)>(), 0..40),
        (bools(), bools(), bools()),
        prop::collection::vec(turn(), 0..40),
        (bools(), bools(), bools(), bools()),
        prop::collection::vec(any::<i64>(), 0..10),
        prop::collection::vec(any::<(bool, bool)>(), 0..10),
    )
        .prop_map(
            |(
                facts,
                states,
                (waits, sleeps, preload_readies),
                turns,
                (endeds, loopings, holds, superseded),
                offsets,
                resets,
            )| Script {
                facts,
                states: states
                    .into_iter()
                    .map(|(active, pause)| State { active, pause })
                    .collect(),
                waits: waits.into(),
                sleeps: sleeps.into(),
                turns: turns.into(),
                preload_readies: preload_readies.into(),
                // the frames succeed; a session fails one at most (below)
                prepares: VecDeque::new(),
                endeds: endeds.into(),
                loopings: loopings.into(),
                holds: holds.into(),
                offsets: offsets.into(),
                resets: resets
                    .into_iter()
                    .map(|(stopping, active)| Reset { stopping, active })
                    .collect(),
                superseded: superseded.into(),
                held: false,
                log: Vec::new(),
            },
        )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(1024))]

    #[test]
    fn a_session_matches_the_c(script in script(), fail_at in prop::option::of(0..40usize)) {
        let mut script = script;
        // at most one failed frame, somewhere in the session
        if let Some(at) = fail_at {
            script.prepares.resize(at.max(script.prepares.len()), true);
            script.prepares.insert(at, false);
        }
        let (rust, c) = both_run(&script);
        prop_assert_eq!(rust, c);
    }

    #[test]
    fn reset_and_eof_match_the_c(script in script()) {
        let (rust, c) = both(&script, mp_media_thread_reset, oracle_mp_media_thread_reset);
        prop_assert_eq!(rust, c);
        let (rust, c) = both(&script, mp_media_thread_eof, oracle_mp_media_thread_eof);
        prop_assert_eq!(rust, c);
    }
}
