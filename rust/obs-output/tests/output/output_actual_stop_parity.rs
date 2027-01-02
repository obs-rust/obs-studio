//! Tier 3 (#6256): the verbatim C `obs_output_actual_stop()` against the
//! Rust shim, on the same real-layout output with real stopping and
//! reconnect stop events and real caption tracks, through the production
//! adapter. The unpause, the wait for the reconnect thread, each capture end, the plugin's
//! stop with its timestamp, the "stop" signal, every caption mutex lock and
//! unlock (each with the output's state as it sees it), and the output,
//! tracks and keyframe tracking afterwards are compared. The one-stop-at-a-time guard (#6491) runs on calls made
//! while a stop already runs, and on a plugin stop that stops the output
//! again from inside it, forced or not. `obs_output_shutdown_stop()`
//! (#7577) runs on the same grid, against the C and against a forced stop
//! that does not look under the guard.
//!
//! Intentional difference (#7705): the wait for the reconnect thread and the
//! shutdown stop's wait for a running stop are the Rust thread owner's and
//! call nothing the oracle can record, so its log of the original leaves them
//! out. Tier 1 has their order (`output_actual_stop.rs`) and what they wait
//! for (`output_threads.rs`).
//!
//! Intentional difference (#7927): who sends the "stop" of a stop that found
//! the output waiting to reconnect is kept in the output's state, which the
//! outputs here do not have, so both sides decide as the C does. Tier 1
//! (`output_actual_stop.rs`, `output_threads.rs`) and
//! `test/cmocka/test_output_thread_owner.c` cover the difference.
use core::ffi::c_void;
use obs_c_oracle::parity::cases;
use obs_output::ffi::output_actual_stop::{obs_output_actual_stop, obs_output_shutdown_stop};
use obs_output::output_slots::MAX_OUTPUT_VIDEO_ENCODERS;
use proptest::prelude::*;

type StopFn = unsafe extern "C" fn(*mut c_void, bool, u64);

/// `struct at_script` of `oracle/output_actual_stop.c`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct Script {
    force: u8,
    in_progress: u8,
    reconnecting: u8,
    reconnect_thread: u8,
    active: u8,
    data_active: u8,
    delay_active: u8,
    delay_capturing: u8,
    delivered_packet: u8,
    data: u8,
    starting: u8,
    plugin_does: u8,
    busy: u8,
    encoders: u8,
    tracks: u32,
    flags: u32,
    stop_code: i32,
    keyframes: u32,
    ts: u64,
}

unsafe extern "C" {
    fn oracle_output_actual_stop_probe(actual: StopFn, script: *const Script) -> u32;
    fn oracle_output_actual_stop_mutants() -> u32;
    fn oracle_output_actual_stop_mutant_probe(index: u32, script: *const Script) -> u32;
    fn oracle_output_actual_stop_script_size() -> usize;
    fn oracle_output_actual_stop_slots() -> u32;
    fn oracle_output_shutdown_stop_probe(actual: StopFn, script: *const Script) -> u32;
    fn oracle_output_shutdown_stop_unchecked_probe(script: *const Script) -> u32;
}

/// The Rust shutdown stop on the probe's call shape.
unsafe extern "C" fn shutdown_as_stop(output: *mut c_void, _force: bool, _ts: u64) {
    // SAFETY: the oracle passes its live real-layout output.
    unsafe { obs_output_shutdown_stop(output) }
}

fn probe(script: &Script) -> u32 {
    // SAFETY: the oracle owns the real-layout output it passes.
    unsafe { oracle_output_actual_stop_probe(obs_output_actual_stop, script) }
}

/// Every slot set.
const ALL_TRACKS: u32 = (1 << MAX_OUTPUT_VIDEO_ENCODERS) - 1;
/// `OBS_OUTPUT_ENCODED`, and `OBS_OUTPUT_VIDEO | OBS_OUTPUT_AUDIO`.
const ENCODED: u32 = 1 << 2;
const AV: u32 = 0b11;

fn bit(bits: u32, n: u32) -> u8 {
    u8::from(bits & (1 << n) != 0)
}

/// The plugin's stop: deactivate, end data, signal stopping, set code,
/// then (#6491) a forced and an unforced stop of the output from inside it.
const NESTED_FORCE: u8 = 1 << 4;
const NESTED_STOP: u8 = 1 << 5;

/// Every combination of the twelve state flags, over seven plugin actions,
/// two flag words and two track layouts (the first and the last slot, or
/// the first with nothing queued and every other slot).
fn grid() -> impl Iterator<Item = Script> {
    let last = 1 << (MAX_OUTPUT_VIDEO_ENCODERS - 1);
    (0..1u32 << 12).flat_map(move |state| {
        (0..7u8).flat_map(move |does| {
            [ENCODED, AV].into_iter().flat_map(move |flags| {
                [1 | last, ALL_TRACKS | (1 << 16)]
                    .into_iter()
                    .map(move |tracks| Script {
                        force: bit(state, 0),
                        in_progress: bit(state, 1),
                        reconnecting: bit(state, 2),
                        reconnect_thread: bit(state, 3),
                        active: bit(state, 4),
                        data_active: bit(state, 5),
                        delay_active: bit(state, 6),
                        delay_capturing: bit(state, 7),
                        delivered_packet: bit(state, 8),
                        data: bit(state, 9),
                        starting: bit(state, 10),
                        // None, deactivate, signal stopping, all four, a
                        // nested forced stop, a nested stop, and a nested
                        // forced stop after the stop signalled its end
                        // (#6678: dropped, unless the output is still active,
                        // as a delayed one kept for a restart is: #6682).
                        plugin_does: [0, 1, 4, 0b1111, NESTED_FORCE, NESTED_STOP, NESTED_FORCE | 4]
                            [usize::from(does)],
                        busy: bit(state, 11),
                        encoders: 0,
                        tracks,
                        flags,
                        stop_code: -4,
                        keyframes: 2,
                        ts: 0x1234_5678_9abc,
                    })
            })
        })
    })
}

/// The output's encoders and what arrived (#8296): a video encoder, an audio
/// encoder, audio received.
const VIDEO_ENCODER: u8 = 1 << 0;
const AUDIO_ENCODER: u8 = 1 << 1;
const AUDIO_RECEIVED: u8 = 1 << 2;

/// The stops of an encoded output that has encoders, over every combination of
/// the state flags: what a stop without a packet waits for (#8296).
fn waiting_grid() -> impl Iterator<Item = Script> {
    let all = VIDEO_ENCODER | AUDIO_ENCODER | AUDIO_RECEIVED;
    grid()
        .filter(|s| s.flags == ENCODED && s.tracks >> 16 == 0 && s.plugin_does <= 1)
        .flat_map(move |script| (1..=all).map(move |encoders| Script { encoders, ..script }))
}

#[test]
fn script_layout_matches_c() {
    // SAFETY: reads constants.
    let (size, slots) = unsafe {
        (
            oracle_output_actual_stop_script_size(),
            oracle_output_actual_stop_slots(),
        )
    };
    assert_eq!(size, size_of::<Script>());
    assert_eq!(usize::try_from(slots), Ok(MAX_OUTPUT_VIDEO_ENCODERS));
}

#[test]
fn every_call_matches_c() {
    for script in grid().chain(waiting_grid()) {
        assert_eq!(probe(&script), 0, "{script:?}");
    }
}

/// Each planted mutant of the original differs from it on some call of the
/// grid.
#[test]
fn planted_mutants_are_caught() {
    // SAFETY: reads a constant.
    let count = unsafe { oracle_output_actual_stop_mutants() };
    assert_eq!(count, 23);
    for index in 0..count {
        assert!(
            grid().chain(waiting_grid()).any(|script| {
                // SAFETY: as in `probe`; the index is in range.
                let result = unsafe { oracle_output_actual_stop_mutant_probe(index, &script) };
                result & 1 != 0
            }),
            "mutant {index} survived"
        );
    }
}

#[test]
fn random_calls_match_c() {
    proptest!(ProptestConfig {
        cases: cases(256), failure_persistence: None,
        ..ProptestConfig::default()
    }, |(
        state in 0u32..1 << 12,
        plugin_does in 0u8..64,
        encoders in 0u8..8,
        tracks in 0..=ALL_TRACKS,
        empty in 0..=ALL_TRACKS,
        flags in any::<u32>(),
        stop_code in any::<i32>(),
        keyframes in 0u32..4,
        ts in any::<u64>(),
    )| {
        let script = Script {
            force: bit(state, 0),
            in_progress: bit(state, 1),
            reconnecting: bit(state, 2),
            reconnect_thread: bit(state, 3),
            active: bit(state, 4),
            data_active: bit(state, 5),
            delay_active: bit(state, 6),
            delay_capturing: bit(state, 7),
            delivered_packet: bit(state, 8),
            data: bit(state, 9),
            starting: bit(state, 10),
            plugin_does,
            busy: bit(state, 11),
            encoders,
            tracks: tracks | ((empty & tracks) << 16),
            flags,
            stop_code,
            keyframes,
            ts,
        };
        prop_assert_eq!(probe(&script), 0, "{:?}", script);
    });
}

/// #7577: the shutdown stop matches the C on every call of the grid. Not with
/// a plugin that calls it again from inside its own stop: that call waits for
/// the stop it runs in, forever, in the C as well. Only the oracle's sleep,
/// which ends the running stop, got the original out of it.
#[test]
fn every_shutdown_stop_matches_c() {
    let nested = NESTED_FORCE | NESTED_STOP;
    for script in grid().filter(|s| s.force != 0 && s.plugin_does & nested == 0) {
        // SAFETY: the oracle owns the real-layout output it passes.
        let result = unsafe { oracle_output_shutdown_stop_probe(shutdown_as_stop, &script) };
        assert_eq!(result, 0, "{script:?}");
    }
}

/// #7577: a forced stop that does not look under the guard differs from the
/// shutdown stop on some call of the grid (an output with nothing left to
/// end), so the grid sees the look.
#[test]
fn shutdown_stop_look_is_caught() {
    assert!(grid().filter(|s| s.force != 0).any(|script| {
        // SAFETY: as in `every_shutdown_stop_matches_c`.
        let result = unsafe { oracle_output_shutdown_stop_unchecked_probe(&script) };
        result & 1 != 0
    }));
}
