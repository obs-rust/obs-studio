//! Tier 3 (#6239): the verbatim C `obs_output_stop()` against the Rust
//! export, on the same real-layout output with a real stopping event, through
//! the production adapter. The log lines (level and text), the forced and
//! delayed stops with the stop code they see, the "stopping" signal with the
//! stop code it sees, every clock read, the stop with its force flag,
//! timestamp and stop code, and the stop code and stopping state after the
//! call are compared. No intentional differences.
use core::ffi::c_void;
use obs_c_oracle::parity::cases;
use obs_output::ffi::output_stop_entry::obs_output_stop;
use proptest::prelude::*;

type StopFn = unsafe extern "C" fn(*mut c_void);

/// `struct se_script` of `oracle/output_stop_entry.c`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct Script {
    null: u8,
    data: u8,
    active: u8,
    reconnecting: u8,
    in_progress: u8,
    spare: [u8; 3],
    flags: u32,
    stop_code: i32,
    active_delay_ns: u64,
}

unsafe extern "C" {
    fn oracle_output_stop_entry_probe(actual: StopFn, script: *const Script) -> u32;
    fn oracle_output_stop_entry_mutants() -> u32;
    fn oracle_output_stop_entry_mutant_probe(index: u32, script: *const Script) -> u32;
    fn oracle_output_stop_entry_script_size() -> usize;
}

// The probes swap the process-wide log handler, which a probe in any other
// module of this binary can swap back mid-call, so every test here runs
// alone in its own process (`super::isolated`).
fn probe(script: &Script) -> u32 {
    // SAFETY: the oracle owns the real-layout output it passes.
    unsafe { oracle_output_stop_entry_probe(obs_output_stop, script) }
}

/// `OBS_OUTPUT_VIDEO`, `_AUDIO`, `_ENCODED`, `_SERVICE`, `_CAN_PAUSE`.
const VIDEO: u32 = 1 << 0;
const AUDIO: u32 = 1 << 1;
const ENCODED: u32 = 1 << 2;
const SERVICE: u32 = 1 << 3;
const CAN_PAUSE: u32 = 1 << 5;

/// A NULL output and a live one, with and without plugin data; every
/// combination of active, reconnecting and a stop in progress; raw and
/// encoded flags; no delay and a running one; a few stop codes.
fn grid() -> impl Iterator<Item = Script> {
    let flags = [
        0,
        VIDEO | AUDIO,
        ENCODED,
        VIDEO | AUDIO | ENCODED | SERVICE,
        !ENCODED,
        u32::MAX,
        VIDEO | AUDIO | CAN_PAUSE,
    ];
    (0..2u8).flat_map(move |null| {
        (0..2u8).flat_map(move |data| {
            (0..8u8).flat_map(move |bits| {
                flags.into_iter().flat_map(move |flags| {
                    [0, 1, 2_000_000_000, u64::MAX]
                        .into_iter()
                        .flat_map(move |active_delay_ns| {
                            [0, -5, -4].into_iter().map(move |stop_code| Script {
                                null,
                                data,
                                active: bits & 1,
                                reconnecting: (bits >> 1) & 1,
                                in_progress: (bits >> 2) & 1,
                                flags,
                                stop_code,
                                active_delay_ns,
                                ..Script::default()
                            })
                        })
                })
            })
        })
    })
}

#[test]
fn script_layout_matches_c() {
    // SAFETY: reads a constant.
    let size = unsafe { oracle_output_stop_entry_script_size() };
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
    let count = unsafe { oracle_output_stop_entry_mutants() };
    assert_eq!(count, 12);
    for index in 0..count {
        assert!(
            grid().any(|script| {
                // SAFETY: as in `probe`; the index is in range.
                let result = unsafe { oracle_output_stop_entry_mutant_probe(index, &script) };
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
        data in 0u8..2,
        active in 0u8..2,
        reconnecting in 0u8..2,
        in_progress in 0u8..2,
        flags in any::<u32>(),
        stop_code in any::<i32>(),
        active_delay_ns in prop_oneof![Just(0u64), any::<u64>()],
    )| {
        let script = Script {
            null, data, active, reconnecting, in_progress, flags, stop_code,
            active_delay_ns, ..Script::default()
        };
        prop_assert_eq!(probe(&script), 0, "{:?}", script);
    });
}
