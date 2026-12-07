//! Tier 3 (#6261): the verbatim C `obs_output_begin_data_capture()` and
//! `obs_output_begin_data_capture_internal()` against the Rust export, on the
//! same real-layout output, through the production adapter. The log lines
//! (level and text), the delayed capture, the raw reset, the capture check,
//! the pairing, the hook, the batch size, the service activation and every
//! signal (each with the output's state as it sees it), the result and the
//! state after the call are compared. No intentional differences.
use core::ffi::c_void;
use obs_c_oracle::parity::cases;
use obs_output::ffi::output_begin_data_capture::obs_output_begin_data_capture;
use obs_output::output_start::{
    OBS_OUTPUT_AUDIO, OBS_OUTPUT_ENCODED, OBS_OUTPUT_SERVICE, OBS_OUTPUT_VIDEO,
};
use proptest::prelude::*;

type BeginFn = unsafe extern "C" fn(*mut c_void, u32) -> bool;

/// `struct bd_script` of `oracle/output_begin_data_capture.c`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct Script {
    null: u8,
    starting: u8,
    active: u8,
    data_active: u8,
    delay_active: u8,
    reconnecting: u8,
    delivered_packet: u8,
    delay_capturing: u8,
    delayed: u8,
    can_begin: u8,
    delay_on_activate: u8,
    spare: u8,
    flags: u32,
    total_frames: i32,
}

unsafe extern "C" {
    fn oracle_output_begin_data_capture_probe(rust_begin: BeginFn, script: *const Script) -> u32;
    fn oracle_output_begin_data_capture_mutants() -> u32;
    fn oracle_output_begin_data_capture_mutant_probe(index: u32, script: *const Script) -> u32;
    fn oracle_output_begin_data_capture_script_size() -> usize;
}

// The probes swap the process-wide log handler, which a probe in any other
// module of this binary can swap back mid-call, so every test here runs
// alone in its own process (`super::isolated`).
fn probe(script: &Script) -> u32 {
    // SAFETY: the oracle owns the real-layout output it passes.
    unsafe { oracle_output_begin_data_capture_probe(obs_output_begin_data_capture, script) }
}

/// Bit i of `bits` sets the i-th state field of the script.
fn script(null: u8, bits: u16, flags: u32, total_frames: i32) -> Script {
    let bit = |i: u16| u8::from(bits & (1 << i) != 0);
    Script {
        null,
        starting: bit(0),
        active: bit(1),
        data_active: bit(2),
        delay_active: bit(3),
        reconnecting: bit(4),
        delivered_packet: bit(5),
        delay_capturing: bit(6),
        delayed: bit(7),
        can_begin: bit(8),
        delay_on_activate: bit(9),
        flags,
        total_frames,
        ..Script::default()
    }
}

/// A NULL output and a live one; every state; raw audio, raw video and
/// audio, encoded, a service output, and all flags.
fn grid() -> impl Iterator<Item = Script> {
    (0..2u8).flat_map(|null| {
        (0..1024u16).flat_map(move |bits| {
            [
                0,
                OBS_OUTPUT_AUDIO,
                OBS_OUTPUT_VIDEO | OBS_OUTPUT_AUDIO,
                OBS_OUTPUT_ENCODED | OBS_OUTPUT_VIDEO | OBS_OUTPUT_AUDIO | OBS_OUTPUT_SERVICE,
                OBS_OUTPUT_ENCODED | OBS_OUTPUT_SERVICE,
                u32::MAX,
            ]
            .into_iter()
            .map(move |flags| script(null, bits, flags, 42))
        })
    })
}

#[test]
fn layout_matches_c() {
    // SAFETY: reads a constant.
    let size = unsafe { oracle_output_begin_data_capture_script_size() };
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
    let count = unsafe { oracle_output_begin_data_capture_mutants() };
    assert_eq!(count, 18);
    for index in 0..count {
        assert!(
            grid().any(|script| {
                // SAFETY: as in `probe`; the index is in range.
                let result =
                    unsafe { oracle_output_begin_data_capture_mutant_probe(index, &script) };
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
        bits in 0u16..1024,
        flags in any::<u32>(),
        frames in any::<i32>(),
    )| {
        let script = script(null, bits, flags, frames);
        prop_assert_eq!(probe(&script), 0, "{:?}", script);
    });
}
