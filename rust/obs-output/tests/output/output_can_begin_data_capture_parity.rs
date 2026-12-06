//! Tier 3 (#6231): the verbatim C `obs_output_can_begin_data_capture()`
//! against the Rust export, on the same real-layout output, through the
//! production adapter. The log lines (level and text), the join with
//! whether a thread was joinable, the presence check with its answer, the
//! result, and the joinable, delay and active state after the call are
//! compared. No intentional differences.
use core::ffi::c_void;
use obs_c_oracle::parity::cases;
use obs_output::ffi::output_can_begin_data_capture::obs_output_can_begin_data_capture;
use proptest::prelude::*;

type CanBeginFn = unsafe extern "C" fn(*const c_void, u32) -> bool;

/// `struct cb_script` of `oracle/output_can_begin_data_capture.c`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct Script {
    null: u8,
    delay_active: u8,
    active: u8,
    joinable: u8,
    video: u8,
    audio: u8,
    service: u8,
    spare: u8,
    video_encoders: u16,
    audio_encoders: u16,
    flags: u32,
    call_flags: u32,
}

unsafe extern "C" {
    fn oracle_output_can_begin_data_capture_probe(actual: CanBeginFn, script: *const Script)
    -> u32;
    fn oracle_output_can_begin_data_capture_mutants() -> u32;
    fn oracle_output_can_begin_data_capture_mutant_probe(index: u32, script: *const Script) -> u32;
    fn oracle_output_can_begin_data_capture_script_size() -> usize;
}

/// `OBS_OUTPUT_VIDEO`, `OBS_OUTPUT_AUDIO`, `OBS_OUTPUT_ENCODED`,
/// `OBS_OUTPUT_SERVICE`.
const VIDEO: u32 = 1 << 0;
const AUDIO: u32 = 1 << 1;
const ENCODED: u32 = 1 << 2;
const SERVICE: u32 = 1 << 3;

// The probes swap the process-wide log handler, which a probe in any other
// module of this binary can swap back mid-call, so every test here runs
// alone in its own process (`super::isolated`).
fn probe(script: &Script) -> u32 {
    // SAFETY: the oracle owns the real-layout output it passes; the
    // stand-in pointers in it are never dereferenced.
    unsafe { oracle_output_can_begin_data_capture_probe(obs_output_can_begin_data_capture, script) }
}

/// A NULL output and a live one; every delay, active and joinable state;
/// the flags argument 0, one flag and all bits; the flag words of raw,
/// encoded and service outputs; the first, the last and no encoder slot;
/// a video, an audio and a service or not.
fn grid() -> impl Iterator<Item = Script> {
    let flag_words = [
        0,
        VIDEO | AUDIO,
        ENCODED,
        ENCODED | VIDEO,
        ENCODED | AUDIO,
        ENCODED | VIDEO | AUDIO,
        ENCODED | VIDEO | AUDIO | SERVICE,
        VIDEO | SERVICE,
    ];
    (0..16u8).flat_map(move |state| {
        flag_words.into_iter().flat_map(move |flags| {
            [0u32, VIDEO, u32::MAX]
                .into_iter()
                .flat_map(move |call_flags| {
                    [0u16, 1, 1 << 9]
                        .into_iter()
                        .flat_map(move |video_encoders| {
                            [0u16, 1, 1 << 5]
                                .into_iter()
                                .flat_map(move |audio_encoders| {
                                    (0..8u8).map(move |present| Script {
                                        null: state & 1,
                                        delay_active: (state >> 1) & 1,
                                        active: (state >> 2) & 1,
                                        joinable: (state >> 3) & 1,
                                        video: present & 1,
                                        audio: (present >> 1) & 1,
                                        service: (present >> 2) & 1,
                                        video_encoders,
                                        audio_encoders,
                                        flags,
                                        call_flags,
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
    let size = unsafe { oracle_output_can_begin_data_capture_script_size() };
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
    let count = unsafe { oracle_output_can_begin_data_capture_mutants() };
    assert_eq!(count, 10);
    for index in 0..count {
        assert!(
            grid().any(|script| {
                // SAFETY: as in `probe`; the index is in range.
                let result =
                    unsafe { oracle_output_can_begin_data_capture_mutant_probe(index, &script) };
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
        delay_active in 0u8..2,
        active in 0u8..2,
        joinable in 0u8..2,
        video in 0u8..2,
        audio in 0u8..2,
        service in 0u8..2,
        video_encoders in 0u16..(1 << 10),
        audio_encoders in 0u16..(1 << 6),
        flags in any::<u32>(),
        call_flags in any::<u32>(),
    )| {
        let script = Script {
            null, delay_active, active, joinable, video, audio, service,
            video_encoders, audio_encoders, flags, call_flags,
            ..Script::default()
        };
        prop_assert_eq!(probe(&script), 0, "{:?}", script);
    });
}
