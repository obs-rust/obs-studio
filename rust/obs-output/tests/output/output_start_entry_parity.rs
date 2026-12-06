//! Tier 3 (#6242): the verbatim C `obs_output_start()` against the Rust
//! export, on the same real-layout output, through the production adapter.
//! The log lines (level and text), the service checks with the service they
//! are given, the delayed and actual starts, the "starting" signal, the
//! result and the starting and delay-active state after the call are
//! compared. No intentional differences.
use core::ffi::c_void;
use obs_c_oracle::parity::cases;
use obs_output::ffi::output_start_entry::obs_output_start;
use proptest::prelude::*;

type StartFn = unsafe extern "C" fn(*mut c_void) -> bool;

/// `struct ss_script` of `oracle/output_start_entry.c`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct Script {
    null: u8,
    data: u8,
    starting: u8,
    delay_active: u8,
    service: u8,
    can_connect: u8,
    initializes: u8,
    delay_starts: u8,
    actual_starts: u8,
    spare: [u8; 3],
    flags: u32,
    delay_sec: u32,
}

unsafe extern "C" {
    fn oracle_output_start_entry_probe(actual: StartFn, script: *const Script) -> u32;
    fn oracle_output_start_entry_mutants() -> u32;
    fn oracle_output_start_entry_mutant_probe(index: u32, script: *const Script) -> u32;
    fn oracle_output_start_entry_script_size() -> usize;
}

// The probes swap the process-wide log handler, which a probe in any other
// module of this binary can swap back mid-call, so every test here runs
// alone in its own process (`super::isolated`).
fn probe(script: &Script) -> u32 {
    // SAFETY: the oracle owns the real-layout output it passes.
    unsafe { oracle_output_start_entry_probe(obs_output_start, script) }
}

/// `OBS_OUTPUT_VIDEO`, `_AUDIO`, `_ENCODED`, `_SERVICE`.
const VIDEO: u32 = 1 << 0;
const AUDIO: u32 = 1 << 1;
const ENCODED: u32 = 1 << 2;
const SERVICE: u32 = 1 << 3;

/// A NULL output and a live one, with and without plugin data; every
/// combination of starting, an active delay, a service and the four
/// stand-in answers; raw, encoded and service flags; no delay and some.
fn grid() -> impl Iterator<Item = Script> {
    let flags = [
        0,
        VIDEO | AUDIO,
        VIDEO | AUDIO | ENCODED | SERVICE,
        SERVICE,
        !SERVICE,
        u32::MAX,
    ];
    (0..2u8).flat_map(move |null| {
        (0..2u8).flat_map(move |data| {
            (0..128u8).flat_map(move |bits| {
                flags.into_iter().flat_map(move |flags| {
                    [0, 1, u32::MAX].into_iter().map(move |delay_sec| Script {
                        null,
                        data,
                        starting: bits & 1,
                        delay_active: (bits >> 1) & 1,
                        service: (bits >> 2) & 1,
                        can_connect: (bits >> 3) & 1,
                        initializes: (bits >> 4) & 1,
                        delay_starts: (bits >> 5) & 1,
                        actual_starts: (bits >> 6) & 1,
                        flags,
                        delay_sec,
                        ..Script::default()
                    })
                })
            })
        })
    })
}

#[test]
fn script_layout_matches_c() {
    // SAFETY: reads a constant.
    let size = unsafe { oracle_output_start_entry_script_size() };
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
    let count = unsafe { oracle_output_start_entry_mutants() };
    assert_eq!(count, 13);
    for index in 0..count {
        assert!(
            grid().any(|script| {
                // SAFETY: as in `probe`; the index is in range.
                let result = unsafe { oracle_output_start_entry_mutant_probe(index, &script) };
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
        bits in 0u8..128,
        flags in any::<u32>(),
        delay_sec in prop_oneof![Just(0u32), any::<u32>()],
    )| {
        let script = Script {
            null, data,
            starting: bits & 1,
            delay_active: (bits >> 1) & 1,
            service: (bits >> 2) & 1,
            can_connect: (bits >> 3) & 1,
            initializes: (bits >> 4) & 1,
            delay_starts: (bits >> 5) & 1,
            actual_starts: (bits >> 6) & 1,
            flags, delay_sec, ..Script::default()
        };
        prop_assert_eq!(probe(&script), 0, "{:?}", script);
    });
}
