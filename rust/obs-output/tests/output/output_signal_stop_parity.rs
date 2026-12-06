//! Tier 3 (#6244): the verbatim C `obs_output_signal_stop()` against the
//! Rust export, on the same real-layout output, through the production
//! adapter. The log lines (level and text), the reconnect callback with the
//! code and the reconnecting state it sees, the capture ends and the
//! reconnect with what they are given and the stop code, reconnecting and
//! delay state each sees, and the state after the call are compared.
//!
//! The one intentional difference is inherited from
//! [`output_reconnect::active`](obs_output::output_reconnect::active): a
//! negative retry setting turns reconnecting off (C: on). The original is
//! compared on every setting from 0 up; a negative one on the export is
//! compared with the original run with 0.
use core::ffi::{c_int, c_void};
use obs_c_oracle::parity::cases;
use obs_output::ffi::output_signal_stop::obs_output_signal_stop;
use proptest::prelude::*;

type SignalStopFn = unsafe extern "C" fn(*mut c_void, c_int);

/// `struct sg_script` of `oracle/output_signal_stop.c`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct Script {
    null: u8,
    has_cb: u8,
    cb_allows: u8,
    cb_flips: u8,
    reconnecting: u8,
    delay_active: u8,
    delay_capturing: u8,
    spare: u8,
    retry_max: i32,
    code: i32,
}

unsafe extern "C" {
    fn oracle_output_signal_stop_probe(actual: SignalStopFn, script: *const Script) -> u32;
    fn oracle_output_signal_stop_probe_off(actual: SignalStopFn, script: *const Script) -> u32;
    fn oracle_output_signal_stop_mutants() -> u32;
    fn oracle_output_signal_stop_mutant_probe(index: u32, script: *const Script) -> u32;
    fn oracle_output_signal_stop_script_size() -> usize;
}

/// Each call through the original; a negative retry setting (off in Rust,
/// on in C) through the original run with 0.
// The probes swap the process-wide log handler, which a probe in any other
// module of this binary can swap back mid-call, so every test here runs
// alone in its own process (`super::isolated`).
fn probe(script: &Script) -> u32 {
    // SAFETY: the oracle owns the real-layout output it passes.
    unsafe {
        if script.retry_max < 0 {
            oracle_output_signal_stop_probe_off(obs_output_signal_stop, script)
        } else {
            oracle_output_signal_stop_probe(obs_output_signal_stop, script)
        }
    }
}

fn script(null: u8, bits: u8, retry_max: i32, code: i32) -> Script {
    Script {
        null,
        has_cb: bits & 1,
        cb_allows: (bits >> 1) & 1,
        cb_flips: (bits >> 2) & 1,
        reconnecting: (bits >> 3) & 1,
        delay_active: (bits >> 4) & 1,
        delay_capturing: (bits >> 5) & 1,
        retry_max,
        code,
        ..Script::default()
    }
}

/// A NULL output and a live one; every callback, reconnecting and delay
/// combination; reconnecting off (0 or negative), one and many retries,
/// and the largest setting; success,
/// every failure code, an unknown positive code and the extremes.
fn grid() -> impl Iterator<Item = Script> {
    (0..2u8).flat_map(|null| {
        (0..64u8).flat_map(move |bits| {
            [i32::MIN, -1, 0, 1, 20, i32::MAX]
                .into_iter()
                .flat_map(move |retry_max| {
                    [0, -1, -2, -3, -4, -5, -6, 1, i32::MIN, i32::MAX]
                        .into_iter()
                        .map(move |code| script(null, bits, retry_max, code))
                })
        })
    })
}

#[test]
fn script_layout_matches_c() {
    // SAFETY: reads a constant.
    let size = unsafe { oracle_output_signal_stop_script_size() };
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
    let count = unsafe { oracle_output_signal_stop_mutants() };
    assert_eq!(count, 16);
    for index in 0..count {
        assert!(
            grid().any(|script| {
                // SAFETY: as in `probe`; the index is in range.
                let result = unsafe { oracle_output_signal_stop_mutant_probe(index, &script) };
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
        bits in 0u8..64,
        retry_max in any::<i32>(),
        code in prop_oneof![-6i32..=1, any::<i32>()],
    )| {
        let script = script(null, bits, retry_max, code);
        prop_assert_eq!(probe(&script), 0, "{:?}", script);
    });
}
