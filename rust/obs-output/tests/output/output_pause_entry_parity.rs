//! Tier 3 (#6236): the verbatim C `obs_output_pause()` against the Rust
//! export, on the same real-layout output, through the production adapter.
//! The log lines (level and text), the route with its argument and the
//! paused state it sees, the signal with the paused state its handlers see,
//! the result, and the paused and active state after the call are compared.
//! No intentional differences.
use core::ffi::c_void;
use obs_c_oracle::parity::cases;
use obs_output::ffi::output_pause_entry::obs_output_pause;
use proptest::prelude::*;

type PauseFn = unsafe extern "C" fn(*mut c_void, bool) -> bool;

/// `struct pe_script` of `oracle/output_pause_entry.c`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct Script {
    null: u8,
    active: u8,
    paused: u8,
    route_ok: u8,
    pause: u8,
    spare: [u8; 3],
    flags: u32,
}

unsafe extern "C" {
    fn oracle_output_pause_entry_probe(actual: PauseFn, script: *const Script) -> u32;
    fn oracle_output_pause_entry_mutants() -> u32;
    fn oracle_output_pause_entry_mutant_probe(index: u32, script: *const Script) -> u32;
    fn oracle_output_pause_entry_script_size() -> usize;
}

/// `OBS_OUTPUT_VIDEO`, `OBS_OUTPUT_AUDIO`, `OBS_OUTPUT_ENCODED`,
/// `OBS_OUTPUT_CAN_PAUSE`.
const VIDEO: u32 = 1 << 0;
const AUDIO: u32 = 1 << 1;
const ENCODED: u32 = 1 << 2;
const CAN_PAUSE: u32 = 1 << 5;

// The probes swap the process-wide log handler, which a probe in any other
// module of this binary can swap back mid-call, so every test here runs
// alone in its own process (`super::isolated`).
fn probe(script: &Script) -> u32 {
    // SAFETY: the oracle owns the real-layout output it passes.
    unsafe { oracle_output_pause_entry_probe(obs_output_pause, script) }
}

/// A NULL output and a live one; every active, paused, route and pause
/// argument; the flag words of raw and encoded outputs with and without
/// `OBS_OUTPUT_CAN_PAUSE`, and all bits.
fn grid() -> impl Iterator<Item = Script> {
    let flag_words = [
        0,
        VIDEO | AUDIO,
        VIDEO | AUDIO | CAN_PAUSE,
        CAN_PAUSE,
        ENCODED | CAN_PAUSE,
        ENCODED | VIDEO | AUDIO,
        ENCODED | VIDEO | AUDIO | CAN_PAUSE,
        u32::MAX,
        !CAN_PAUSE,
        !ENCODED,
    ];
    (0..32u8).flat_map(move |state| {
        flag_words.into_iter().map(move |flags| Script {
            null: state & 1,
            active: (state >> 1) & 1,
            paused: (state >> 2) & 1,
            route_ok: (state >> 3) & 1,
            pause: (state >> 4) & 1,
            flags,
            ..Script::default()
        })
    })
}

#[test]
fn script_layout_matches_c() {
    // SAFETY: reads a constant.
    let size = unsafe { oracle_output_pause_entry_script_size() };
    assert_eq!(size, size_of::<Script>());
}

#[test]
fn every_call_matches_c() {
    if !super::isolated(concat!(module_path!(), "::every_call_matches_c")) {
        return;
    }
    for script in grid() {
        assert_eq!(probe(&script), 0, "{script:?}");
    }
}

/// Each planted mutant of the original differs from it on some call of the
/// grid.
#[test]
fn planted_mutants_are_caught() {
    if !super::isolated(concat!(module_path!(), "::planted_mutants_are_caught")) {
        return;
    }
    // SAFETY: reads a constant.
    let count = unsafe { oracle_output_pause_entry_mutants() };
    assert_eq!(count, 12);
    for index in 0..count {
        assert!(
            grid().any(|script| {
                // SAFETY: as in `probe`; the index is in range.
                let result = unsafe { oracle_output_pause_entry_mutant_probe(index, &script) };
                result & 1 != 0
            }),
            "mutant {index} survived"
        );
    }
}

#[test]
fn random_calls_match_c() {
    if !super::isolated(concat!(module_path!(), "::random_calls_match_c")) {
        return;
    }
    proptest!(ProptestConfig {
        cases: cases(256), failure_persistence: None,
        ..ProptestConfig::default()
    }, |(
        null in 0u8..2,
        active in 0u8..2,
        paused in 0u8..2,
        route_ok in 0u8..2,
        pause in 0u8..2,
        flags in any::<u32>(),
    )| {
        let script = Script {
            null, active, paused, route_ok, pause, flags,
            ..Script::default()
        };
        prop_assert_eq!(probe(&script), 0, "{:?}", script);
    });
}
