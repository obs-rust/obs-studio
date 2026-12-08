//! Tier 3 (#5653): the verbatim C `obs_encoder_set_audio()` against the Rust
//! export, on the same real-layout encoder, through the production adapter
//! and the same recording stand-ins for the sample rate call and the name
//! lookup. The call logs (each stand-in call with its arguments and the
//! encoder's media and timebase at that moment, each log line's level and
//! text) and the encoder's fields after the call are compared. No
//! intentional differences.
use core::ffi::c_void;
use obs_c_oracle::parity::cases;
use obs_output::ffi::encoder_set_audio::obs_encoder_set_audio;
use proptest::prelude::*;

type SetFn = unsafe extern "C" fn(*mut c_void, *mut c_void);

/// `struct sa_script` of `oracle/encoder_set_audio.c`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct Script {
    null: u8,
    kind: i32,
    active: u8,
    initialized: u8,
    old_media: u8,
    next: u8,
    rate: u32,
}

unsafe extern "C" {
    fn oracle_encoder_set_audio_probe(set: SetFn, script: *const Script) -> u32;
    fn oracle_encoder_set_audio_mutants() -> u32;
    fn oracle_encoder_set_audio_mutant_probe(index: u32, script: *const Script) -> u32;
}

// The probes swap the process-wide log handler, which a probe in any other
// module of this binary can swap back mid-call, so every test here runs
// alone in its own process (`super::isolated`).
fn probe(script: &Script) -> u32 {
    // SAFETY: the oracle owns the real-layout encoder and the stand-in
    // audios it passes; the stand-ins never touch a real audio output.
    unsafe { oracle_encoder_set_audio_probe(obs_encoder_set_audio, script) }
}

/// A NULL encoder; audio, video and an unknown type; every active and
/// initialized state; each old and new audio; audio 3 at 0, 8000 and the
/// largest rate.
fn grid() -> impl Iterator<Item = Script> {
    (0..2u8).flat_map(|null| {
        [0i32, 1, 5].into_iter().flat_map(move |kind| {
            (0..4u8).flat_map(move |flags| {
                (0..4u8).flat_map(move |old_media| {
                    (0..4u8).flat_map(move |next| {
                        [0u32, 8000, u32::MAX].into_iter().map(move |rate| Script {
                            null,
                            kind,
                            active: flags & 1,
                            initialized: flags >> 1,
                            old_media,
                            next,
                            rate,
                        })
                    })
                })
            })
        })
    })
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
    let count = unsafe { oracle_encoder_set_audio_mutants() };
    assert_eq!(count, 10);
    for index in 0..count {
        assert!(
            grid().any(|script| {
                // SAFETY: as in `probe`; the index is in range.
                let result = unsafe { oracle_encoder_set_audio_mutant_probe(index, &script) };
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
        kind in any::<i32>(),
        active in 0u8..2,
        initialized in 0u8..2,
        old_media in 0u8..4,
        next in 0u8..4,
        rate in any::<u32>(),
    )| {
        let script = Script {
            null,
            kind,
            active,
            initialized,
            old_media,
            next,
            rate,
        };
        prop_assert_eq!(probe(&script), 0, "{:?}", script);
    });
}
