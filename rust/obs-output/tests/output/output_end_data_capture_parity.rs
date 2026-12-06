//! Tier 3 (#6248): the verbatim C `obs_output_end_data_capture()` and
//! `obs_output_end_data_capture_internal()` against the Rust exports, on the
//! same real-layout output with a real stopping event, through the
//! production adapter. The log lines (level and text), the stop parameters'
//! copy and signal (with the token that ties them), the frame log, every
//! thread start (which body, its argument, and the state it sees), every
//! join, an inline thread body and the state after the call are compared.
//! No intentional differences.
use core::ffi::c_void;
use obs_c_oracle::parity::cases;
use obs_output::ffi::output_end_data_capture::{
    Calldata, obs_output_end_data_capture, obs_output_end_data_capture_with_signal,
};
use obs_output::output_stop::{OBS_OUTPUT_ENCODED, OBS_OUTPUT_VIDEO};
use proptest::prelude::*;

type PublicFn = unsafe extern "C" fn(*mut c_void);
type InternalFn = unsafe extern "C" fn(*mut c_void, bool);

/// `struct ed_script` of `oracle/output_end_data_capture.c`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct Script {
    null: u8,
    /// 0: the public entry; 1: the internal one without the signal; 2: with.
    mode: u8,
    starting: u8,
    active: u8,
    data_active: u8,
    delay_active: u8,
    delay_capturing: u8,
    end_thread_active: u8,
    end_thread_joinable: u8,
    in_progress: u8,
    spare: [u8; 2],
    flags: u32,
    restart_refs: i32,
    create_ret: i32,
    stop_code: i32,
}

unsafe extern "C" {
    fn oracle_output_end_data_capture_probe(
        public_entry: PublicFn,
        rust_internal: InternalFn,
        script: *const Script,
    ) -> u32;
    fn oracle_output_end_data_capture_mutants() -> u32;
    fn oracle_output_end_data_capture_mutant_probe(index: u32, script: *const Script) -> u32;
    fn oracle_output_end_data_capture_script_size() -> usize;
    fn oracle_output_end_data_capture_calldata_size() -> usize;
}

// The probes swap the process-wide log handler, which a probe in any other
// module of this binary can swap back mid-call, so every test here runs
// alone in its own process (`super::isolated`).
fn probe(script: &Script) -> u32 {
    // SAFETY: the oracle owns the real-layout output it passes.
    unsafe {
        oracle_output_end_data_capture_probe(
            obs_output_end_data_capture,
            obs_output_end_data_capture_with_signal,
            script,
        )
    }
}

#[allow(clippy::too_many_arguments)]
fn script(
    null: u8,
    mode: u8,
    bits: u8,
    flags: u32,
    restart_refs: i32,
    create_ret: i32,
    stop_code: i32,
) -> Script {
    Script {
        null,
        mode,
        starting: bits & 1,
        active: (bits >> 1) & 1,
        data_active: (bits >> 2) & 1,
        delay_active: (bits >> 3) & 1,
        delay_capturing: (bits >> 4) & 1,
        end_thread_active: (bits >> 5) & 1,
        end_thread_joinable: (bits >> 6) & 1,
        in_progress: (bits >> 7) & 1,
        flags,
        restart_refs,
        create_ret,
        stop_code,
        ..Script::default()
    }
}

/// A NULL output and a live one; each entry; every state; raw, encoded,
/// video and all flags; no, one and negative restart references; a thread
/// start that works and one that fails; success and a failure code.
fn grid() -> impl Iterator<Item = Script> {
    (0..2u8).flat_map(|null| {
        (0..3u8).flat_map(move |mode| {
            (0..=255u8).flat_map(move |bits| {
                [
                    0,
                    OBS_OUTPUT_ENCODED,
                    OBS_OUTPUT_VIDEO,
                    OBS_OUTPUT_ENCODED | OBS_OUTPUT_VIDEO,
                    u32::MAX,
                ]
                .into_iter()
                .flat_map(move |flags| {
                    [0, 1, -1].into_iter().flat_map(move |refs| {
                        [0, 11].into_iter().flat_map(move |ret| {
                            [0, -4]
                                .into_iter()
                                .map(move |code| script(null, mode, bits, flags, refs, ret, code))
                        })
                    })
                })
            })
        })
    })
}

#[test]
fn layouts_match_c() {
    // SAFETY: reads constants.
    let (script, calldata) = unsafe {
        (
            oracle_output_end_data_capture_script_size(),
            oracle_output_end_data_capture_calldata_size(),
        )
    };
    assert_eq!(script, size_of::<Script>());
    assert_eq!(calldata, size_of::<Calldata>());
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
    let count = unsafe { oracle_output_end_data_capture_mutants() };
    assert_eq!(count, 20);
    for index in 0..count {
        assert!(
            grid().any(|script| {
                // SAFETY: as in `probe`; the index is in range.
                let result = unsafe { oracle_output_end_data_capture_mutant_probe(index, &script) };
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
        mode in 0u8..3,
        bits in any::<u8>(),
        flags in any::<u32>(),
        refs in any::<i32>(),
        ret in prop_oneof![Just(0i32), any::<i32>()],
        code in any::<i32>(),
    )| {
        let script = script(null, mode, bits, flags, refs, ret, code);
        prop_assert_eq!(probe(&script), 0, "{:?}", script);
    });
}
