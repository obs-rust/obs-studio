//! Tier 3 (#5655): the verbatim C `obs_output_audio()` against the Rust
//! export, on the same real-layout output and encoders, through the
//! production adapter and the same recording stand-ins for the encoded
//! flag, the first slot and `obs_encoder_audio()`. The call logs (each
//! stand-in call with its arguments, each log line's level and text), the
//! result and the output's fields after the call are compared. No
//! intentional differences.
use core::ffi::c_void;
use obs_c_oracle::parity::cases;
use obs_output::ffi::output_audio::obs_output_audio;
use proptest::prelude::*;

type AudioFn = unsafe extern "C" fn(*const c_void) -> *mut c_void;

/// `struct oa_script` of `oracle/output_audio.c`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct Script {
    null: u8,
    flags: u32,
    own: u8,
    occupied: u8,
    media: u16,
}

unsafe extern "C" {
    fn oracle_output_audio_probe(audio: AudioFn, script: *const Script) -> u32;
    fn oracle_output_audio_mutants() -> u32;
    fn oracle_output_audio_mutant_probe(index: u32, script: *const Script) -> u32;
}

/// `OBS_OUTPUT_VIDEO`, `_AUDIO`, `_ENCODED` and `_MULTI_TRACK`.
const FLAGS: [u32; 6] = [0, 2, 4, 6, 4 | 16, 1 | 2 | 4 | 16];

// The probes swap the process-wide log handler, which a probe in any other
// module of this binary can swap back mid-call, so every test here runs
// alone in its own process (`super::isolated`).
fn probe(script: &Script) -> u32 {
    // SAFETY: the oracle owns the real-layout output, encoders and the
    // stand-in audios it passes; nothing touches a real audio output.
    unsafe { oracle_output_audio_probe(obs_output_audio, script) }
}

/// A NULL output; raw and encoded flags; a NULL and a set own audio; every
/// occupancy mask of the six slots; each encoder's media from a few
/// patterns (all set, all NULL, alternating, the first NULL).
fn grid() -> impl Iterator<Item = Script> {
    (0..2u8).flat_map(|null| {
        FLAGS.into_iter().flat_map(move |flags| {
            [0u8, 1].into_iter().flat_map(move |own| {
                (0..64u8).flat_map(move |occupied| {
                    [0x0aaa_u16, 0, 0x0999, 0x0aa8, 0x0fff]
                        .into_iter()
                        .map(move |media| Script {
                            null,
                            flags,
                            own,
                            occupied,
                            media,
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
    let count = unsafe { oracle_output_audio_mutants() };
    assert_eq!(count, 8);
    for index in 0..count {
        assert!(
            grid().any(|script| {
                // SAFETY: as in `probe`; the index is in range.
                let result = unsafe { oracle_output_audio_mutant_probe(index, &script) };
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
        flags in any::<u32>(),
        own in 0u8..4,
        occupied in 0u8..64,
        media in 0u16..0x1000,
    )| {
        let script = Script { null, flags, own, occupied, media };
        prop_assert_eq!(probe(&script), 0, "{:?}", script);
    });
}
