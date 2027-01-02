//! Tier 3: the Rust `mp_cache_thread_run()` against the original C loop
//! (`cache-thread.c.h`, built as `obs_c_oracle::media_cache_thread`). The
//! loop touches the cache only through its `struct mp_cache_host`, so each
//! case gives both loops the same scripted cache through the same C table
//! and compares the result and every step they called, in order.

use core::mem::{offset_of, size_of};

use obs_c_oracle::media_cache_thread::{
    CACHE_THREAD_LAYOUT_LEN, oracle_mp_cache_thread_layout, oracle_mp_cache_thread_run,
};
use obs_media_playback::cache_thread::{Facts, State};
use obs_media_playback::control::{Action, Reset, Turn};
use obs_media_playback::ffi::cache_thread::{MpCacheHost, mp_cache_thread_run};
use proptest::prelude::*;

use super::cache_thread::{Call, Script, c_table};

/// Runs `script` through the Rust loop and through the C loop.
fn both(script: &Script) -> ((bool, Vec<Call>), (bool, Vec<Call>)) {
    let mut ours = script.clone();
    let table = c_table(&mut ours);
    // SAFETY: every pointer is set and `ours` outlives the call.
    let ok = unsafe { mp_cache_thread_run(&raw const table) };
    let rust = (ok, ours.log);

    let mut theirs = script.clone();
    let table = c_table(&mut theirs);
    // SAFETY: the same table; the oracle's layout matches (see below).
    let ok = unsafe { oracle_mp_cache_thread_run((&raw const table).cast()) };
    (rust, (ok, theirs.log))
}

#[test]
fn the_structs_have_the_c_layout() {
    let mut c = [0usize; CACHE_THREAD_LAYOUT_LEN];
    // SAFETY: writes CACHE_THREAD_LAYOUT_LEN values.
    unsafe { oracle_mp_cache_thread_layout(&raw mut c) };
    let ours = [
        size_of::<Facts>(),
        offset_of!(Facts, has_video),
        offset_of!(Facts, has_audio),
        offset_of!(Facts, has_video_frames),
        offset_of!(Facts, has_seek_cb),
        offset_of!(Facts, has_preload_cb),
        offset_of!(Facts, has_stop_cb),
        size_of::<State>(),
        offset_of!(State, active),
        offset_of!(State, pause),
        size_of::<MpCacheHost>(),
        offset_of!(MpCacheHost, opaque),
        offset_of!(MpCacheHost, decode),
        offset_of!(MpCacheHost, facts),
        offset_of!(MpCacheHost, state),
        offset_of!(MpCacheHost, wait),
        offset_of!(MpCacheHost, sleep),
        offset_of!(MpCacheHost, take),
        offset_of!(MpCacheHost, reset_ts),
        offset_of!(MpCacheHost, seek_to),
        offset_of!(MpCacheHost, seek_next_ts),
        offset_of!(MpCacheHost, due_now),
        offset_of!(MpCacheHost, next_video),
        offset_of!(MpCacheHost, next_audio),
        offset_of!(MpCacheHost, send_preload_frame),
        offset_of!(MpCacheHost, reach_end),
        offset_of!(MpCacheHost, looping),
        offset_of!(MpCacheHost, hold),
        offset_of!(MpCacheHost, ended),
        offset_of!(MpCacheHost, end),
        offset_of!(MpCacheHost, begin_restart),
        offset_of!(MpCacheHost, restart),
        offset_of!(MpCacheHost, clear_pause),
        offset_of!(MpCacheHost, stop_superseded),
        offset_of!(MpCacheHost, report_stop),
        offset_of!(MpCacheHost, advance),
    ];
    assert_eq!(ours, c);
}

#[test]
fn a_failed_decode_matches_the_c() {
    let script = Script {
        decode_fails: true,
        ..Script::default()
    };
    let (rust, c) = both(&script);
    assert_eq!(rust, c);
    assert_eq!(c, (false, vec![Call::Decode]));
}

#[test]
fn the_end_and_restart_match_the_c() {
    let script = Script {
        facts: Facts {
            has_video: true,
            has_audio: true,
            has_video_frames: true,
            has_seek_cb: true,
            has_preload_cb: true,
            has_stop_cb: true,
        },
        states: [State {
            active: true,
            pause: false,
        }]
        .into(),
        turns: [Turn::default()].into(),
        reach_ends: [true].into(),
        loopings: [true].into(),
        endeds: [true].into(),
        offsets: [-5].into(),
        resets: [Reset {
            stopping: true,
            active: false,
        }]
        .into(),
        ..Script::default()
    };
    let (rust, c) = both(&script);
    assert_eq!(rust, c);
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

fn turn() -> impl Strategy<Value = Turn> {
    (action(), any::<bool>(), any::<bool>(), any::<i64>()).prop_map(
        |(action, preload_frame, pause, seek_pos)| Turn {
            action,
            preload_frame,
            pause,
            seek_pos,
        },
    )
}

fn facts() -> impl Strategy<Value = Facts> {
    any::<[bool; 6]>().prop_map(|b| Facts {
        has_video: b[0],
        has_audio: b[1],
        has_video_frames: b[2],
        has_seek_cb: b[3],
        has_preload_cb: b[4],
        has_stop_cb: b[5],
    })
}

fn bools() -> impl Strategy<Value = Vec<bool>> {
    prop::collection::vec(any::<bool>(), 0..40)
}

/// A scripted cache: its facts, then the answers of each step in order.
fn script() -> impl Strategy<Value = Script> {
    (
        (any::<bool>(), facts()),
        prop::collection::vec(any::<(bool, bool)>(), 0..40),
        (bools(), bools()),
        prop::collection::vec(turn(), 0..40),
        (bools(), bools(), bools(), bools()),
        prop::collection::vec(any::<i64>(), 0..10),
        prop::collection::vec(any::<(bool, bool)>(), 0..10),
    )
        .prop_map(
            |(
                (decode_fails, facts),
                states,
                (waits, sleeps),
                turns,
                (reach_ends, loopings, endeds, superseded),
                offsets,
                resets,
            )| Script {
                // a failed decode is rare: the rest of the script would go unused
                decode_fails: decode_fails && turns.is_empty(),
                facts,
                states: states
                    .into_iter()
                    .map(|(active, pause)| State { active, pause })
                    .collect(),
                waits: waits.into(),
                sleeps: sleeps.into(),
                turns: turns.into(),
                reach_ends: reach_ends.into(),
                loopings: loopings.into(),
                endeds: endeds.into(),
                offsets: offsets.into(),
                resets: resets
                    .into_iter()
                    .map(|(stopping, active)| Reset { stopping, active })
                    .collect(),
                superseded: superseded.into(),
                log: Vec::new(),
            },
        )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(1024))]

    #[test]
    fn a_session_matches_the_c(script in script()) {
        let (rust, c) = both(&script);
        prop_assert_eq!(rust, c);
    }
}
