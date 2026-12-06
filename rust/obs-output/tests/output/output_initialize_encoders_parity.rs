//! Tier 3 (#6212): the verbatim C `obs_output_initialize_encoders()`
//! against the Rust export, on the same real-layout output and encoders,
//! through the production adapter. Every log line (level and text), every
//! encoder initialization, last-error read and last-error write, and the
//! result are compared. No intentional differences.
use core::ffi::c_void;
use obs_c_oracle::parity::cases;
use obs_output::ffi::output_initialize_encoders::obs_output_initialize_encoders;
use proptest::prelude::*;

type InitFn = unsafe extern "C" fn(*mut c_void, u32) -> bool;

const VIDEO: u32 = 1 << 0;
const AUDIO: u32 = 1 << 1;
const ENCODED: u32 = 1 << 2;

/// `struct ie_script` of `oracle/output_initialize_encoders.c`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct Script {
    null: u8,
    active: u8,
    delay_active: u8,
    audio_slots: u8,
    audio_failing: u8,
    audio_errors: u8,
    video_slots: u16,
    video_failing: u16,
    video_errors: u16,
    flags: u32,
    call_flags: u32,
}

unsafe extern "C" {
    fn oracle_output_initialize_encoders_probe(actual: InitFn, script: *const Script) -> u32;
    fn oracle_output_initialize_encoders_mutants() -> u32;
    fn oracle_output_initialize_encoders_mutant_probe(index: u32, script: *const Script) -> u32;
    fn oracle_output_initialize_encoders_slots(out: *mut usize);
}

// The probes swap the process-wide log handler, which a probe in any other
// module of this binary can swap back mid-call, so every test here runs
// alone in its own process (`super::isolated`).
fn probe(script: &Script) -> u32 {
    // SAFETY: the oracle owns the real-layout output and encoders it passes.
    unsafe { oracle_output_initialize_encoders_probe(obs_output_initialize_encoders, script) }
}

/// `MAX_OUTPUT_VIDEO_ENCODERS` and `MAX_OUTPUT_AUDIO_ENCODERS`.
fn slots() -> (usize, usize) {
    let mut out = [0usize; 2];
    // SAFETY: writes two values.
    unsafe { oracle_output_initialize_encoders_slots(out.as_mut_ptr()) };
    (out[0], out[1])
}

/// Occupancies of `count` slots: none, the first, the second and the last,
/// every one.
fn occupancies(count: usize) -> [u16; 4] {
    let all = u16::try_from((1u32 << count) - 1).unwrap();
    [0, 1, 0b10 | (1 << (count - 1)), all]
}

/// The slot that fails, as a mask over the occupancy: none, the first
/// occupied, the last occupied.
fn failures(occupied: u16) -> [u16; 3] {
    [
        0,
        occupied.isolate_lowest_one(),
        occupied.isolate_highest_one(),
    ]
}

/// A NULL output; raw or encoded with each media flag; active or not with
/// its delay active or not; every occupancy pattern of both slot kinds; no
/// failure or the first or last occupied encoder of either kind failing,
/// with and without a last error; the caller's flags varied.
fn grid() -> Vec<Script> {
    let (video_count, audio_count) = slots();
    assert_eq!((video_count, audio_count), (10, 6));
    let mut out = Vec::new();
    for null in 0..2u8 {
        for flags in [
            0,
            VIDEO | AUDIO,
            ENCODED,
            ENCODED | VIDEO,
            ENCODED | AUDIO,
            ENCODED | VIDEO | AUDIO,
        ] {
            for active in 0..2u8 {
                for delay_active in 0..2u8 {
                    for video_slots in occupancies(video_count) {
                        for audio_slots in occupancies(audio_count) {
                            let audio = u8::try_from(audio_slots).unwrap();
                            for video_failing in failures(video_slots) {
                                for audio_failing in failures(audio_slots) {
                                    let audio_failing = u8::try_from(audio_failing).unwrap();
                                    for errors in 0..2u8 {
                                        out.push(Script {
                                            null,
                                            active,
                                            delay_active,
                                            audio_slots: audio,
                                            audio_failing,
                                            audio_errors: if errors == 1 { audio } else { 0 },
                                            video_slots,
                                            video_failing,
                                            video_errors: if errors == 1 { video_slots } else { 0 },
                                            flags,
                                            call_flags: if errors == 1 { u32::MAX } else { 0 },
                                        });
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    out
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
    let count = unsafe { oracle_output_initialize_encoders_mutants() };
    assert_eq!(count, 8);
    let grid = grid();
    for index in 0..count {
        assert!(
            grid.iter().any(|script| {
                // SAFETY: as in `probe`; the index is in range.
                let result =
                    unsafe { oracle_output_initialize_encoders_mutant_probe(index, script) };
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
        delay_active in 0u8..2,
        audio_slots in 0u8..64,
        audio_failing in 0u8..64,
        audio_errors in 0u8..64,
        video_slots in 0u16..1024,
        video_failing in 0u16..1024,
        video_errors in 0u16..1024,
        flags in any::<u32>(),
        call_flags in any::<u32>(),
    )| {
        let script = Script {
            null, active, delay_active, audio_slots, audio_failing, audio_errors,
            video_slots, video_failing, video_errors, flags, call_flags,
        };
        prop_assert_eq!(probe(&script), 0, "{:?}", script);
    });
}
