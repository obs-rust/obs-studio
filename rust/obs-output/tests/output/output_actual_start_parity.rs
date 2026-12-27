//! Tier 3 (#6252, #8092): the verbatim C `obs_output_actual_start()` and
//! `obs_output_actual_start_checked()` against the Rust shim, on the same
//! real-layout output with a real stopping event and real caption tracks,
//! through the production adapter. The stopping event wait, the plugin's
//! start with what it sees (stop code, last error, `starting`, plugin data,
//! restart count), the frame baseline, every caption mutex lock (with the
//! restart count and `starting` at the lock) and unlock, the result, the
//! checked start's already-starting warning, and the output and tracks
//! afterwards are compared. No intentional differences.
use core::ffi::c_void;
use obs_c_oracle::parity::cases;
use obs_output::ffi::output_actual_start::obs_output_actual_start;
use obs_output::ffi::output_actual_start::obs_output_actual_start_checked;
use obs_output::output_slots::MAX_OUTPUT_VIDEO_ENCODERS;
use proptest::prelude::*;

type StartFn = unsafe extern "C" fn(*mut c_void) -> bool;

/// `struct as_script` of `oracle/output_actual_start.c`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct Script {
    data: u8,
    success: u8,
    last_error: u8,
    spare: u8,
    tracks: u32,
    stop_code: i32,
    restart_refs: i32,
}

unsafe extern "C" {
    fn oracle_output_actual_start_probe(actual: StartFn, script: *const Script) -> u32;
    fn oracle_output_actual_start_checked_probe(actual: StartFn, script: *const Script) -> u32;
    fn oracle_output_actual_start_mutants() -> u32;
    fn oracle_output_actual_start_mutant_probe(index: u32, script: *const Script) -> u32;
    fn oracle_output_actual_start_script_size() -> usize;
    fn oracle_output_actual_start_slots() -> u32;
}

/// The oracle installs its own process-wide log handler around each run, so
/// every test that invokes these probes runs in its own child process.
fn probe(script: &Script) -> u32 {
    // SAFETY: the oracle owns the real-layout output it passes.
    unsafe { oracle_output_actual_start_probe(obs_output_actual_start, script) }
}

fn checked_probe(script: &Script) -> u32 {
    // SAFETY: the oracle owns the real-layout output it passes.
    unsafe { oracle_output_actual_start_checked_probe(obs_output_actual_start_checked, script) }
}

/// Every slot set.
const ALL_TRACKS: u32 = (1 << MAX_OUTPUT_VIDEO_ENCODERS) - 1;

/// With and without plugin data, a start that succeeds or fails, with and
/// without an old error; no track, the first, the last, both, every one;
/// a few stop codes and restart counts.
fn grid() -> impl Iterator<Item = Script> {
    let last = 1 << (MAX_OUTPUT_VIDEO_ENCODERS - 1);
    (0..8u8).flat_map(move |bits| {
        [0, 1, last, 1 | last, ALL_TRACKS, 0b10_1010]
            .into_iter()
            .flat_map(move |tracks| {
                [0, -4, -5].into_iter().flat_map(move |stop_code| {
                    [-1, 0, 1, 2, i32::MIN, i32::MAX]
                        .into_iter()
                        .map(move |restart_refs| Script {
                            data: bits & 1,
                            success: (bits >> 1) & 1,
                            last_error: (bits >> 2) & 1,
                            tracks,
                            stop_code,
                            restart_refs,
                            ..Script::default()
                        })
                })
            })
    })
}

#[test]
fn script_layout_matches_c() {
    // SAFETY: reads constants.
    let (size, slots) = unsafe {
        (
            oracle_output_actual_start_script_size(),
            oracle_output_actual_start_slots(),
        )
    };
    assert_eq!(size, size_of::<Script>());
    assert_eq!(usize::try_from(slots), Ok(MAX_OUTPUT_VIDEO_ENCODERS));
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

#[test]
fn checked_every_call_matches_c() {
    if !super::isolated(concat!(module_path!(), "::checked_every_call_matches_c")) {
        return;
    }
    for base in grid() {
        for spare in 0..=3u8 {
            let script = Script { spare, ..base };
            assert_eq!(checked_probe(&script), 0, "{script:?}");
        }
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
    let count = unsafe { oracle_output_actual_start_mutants() };
    assert_eq!(count, 13);
    for index in 0..count {
        assert!(
            grid().any(|script| {
                // SAFETY: as in `probe`; the index is in range.
                let result = unsafe { oracle_output_actual_start_mutant_probe(index, &script) };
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
        data in 0u8..2,
        success in 0u8..2,
        last_error in 0u8..2,
        tracks in 0..=ALL_TRACKS,
        stop_code in any::<i32>(),
        restart_refs in any::<i32>(),
    )| {
        let script = Script {
            data, success, last_error, tracks, stop_code, restart_refs,
            ..Script::default()
        };
        prop_assert_eq!(probe(&script), 0, "{:?}", script);
    });
}
