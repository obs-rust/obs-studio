//! Tier 3 (#6259): the verbatim C `obs_output_remove_encoder()` and
//! `obs_output_remove_encoder_internal()` against the Rust exports, on the
//! same real-layout output and encoders, through the production adapter.
//! The log lines (level and text), each release with the encoder it is
//! given and every slot as it sees them, and every slot after the call are
//! compared. No intentional differences.
use core::ffi::c_void;
use obs_c_oracle::parity::cases;
use obs_output::ffi::output_remove_encoder::{
    obs_output_remove_encoder, obs_output_remove_encoder_internal,
};
use proptest::prelude::*;

type RemoveFn = unsafe extern "C" fn(*mut c_void, *mut c_void);

/// `struct re_script` of `oracle/output_remove_encoder.c`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct Script {
    null: u8,
    active: u8,
    entry: u8,
    spare: u8,
    video_doomed: u16,
    video_other: u16,
    audio_doomed: u16,
    audio_other: u16,
    encoder_type: i32,
}

unsafe extern "C" {
    fn oracle_output_remove_encoder_probe(actual: RemoveFn, script: *const Script) -> u32;
    fn oracle_output_remove_encoder_mutants() -> u32;
    fn oracle_output_remove_encoder_mutant_probe(index: u32, script: *const Script) -> u32;
    fn oracle_output_remove_encoder_script_size() -> usize;
}

// The probes swap the process-wide log handler, which a probe in any other
// module of this binary can swap back mid-call, so every test here runs
// alone in its own process (`super::isolated`).
fn probe(script: &Script) -> u32 {
    let actual: RemoveFn = if script.entry != 0 {
        obs_output_remove_encoder
    } else {
        obs_output_remove_encoder_internal
    };
    // SAFETY: the oracle owns the real-layout output and encoders it passes.
    unsafe { oracle_output_remove_encoder_probe(actual, script) }
}

/// Slot layouts: empty, the encoder in the first, last, some or every
/// slot, another encoder beside it, and another encoder only.
const VIDEO_LAYOUTS: [(u16, u16); 7] = [
    (0, 0),
    (0b1, 0),
    (0b10_0000_0000, 0b1),
    (0b101, 0b10),
    (0x3ff, 0),
    (0, 0x3ff),
    (0b10_1010_1010, 0b01_0101_0101),
];
const AUDIO_LAYOUTS: [(u16, u16); 6] = [
    (0, 0),
    (0b1, 0),
    (0b10_0000, 0b1),
    (0b101, 0b10),
    (0x3f, 0),
    (0b10_1010, 0b01_0101),
];

/// A NULL output and a live one, active or not, both entries, a video, an
/// audio and three other encoder types, over every slot layout.
fn grid() -> impl Iterator<Item = Script> {
    (0..2u8).flat_map(|null| {
        (0..2u8).flat_map(move |active| {
            (0..2u8).flat_map(move |entry| {
                [1, 0, 2, -1, i32::MAX]
                    .into_iter()
                    .flat_map(move |encoder_type| {
                        VIDEO_LAYOUTS.into_iter().flat_map(move |(vd, vo)| {
                            AUDIO_LAYOUTS.into_iter().map(move |(ad, ao)| Script {
                                null,
                                active,
                                entry,
                                video_doomed: vd,
                                video_other: vo,
                                audio_doomed: ad,
                                audio_other: ao,
                                encoder_type,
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
    let size = unsafe { oracle_output_remove_encoder_script_size() };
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
    let count = unsafe { oracle_output_remove_encoder_mutants() };
    assert_eq!(count, 12);
    for index in 0..count {
        assert!(
            grid().any(|script| {
                // SAFETY: as in `probe`; the index is in range.
                let result = unsafe { oracle_output_remove_encoder_mutant_probe(index, &script) };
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
        entry in 0u8..2,
        video_doomed in 0u16..0x400,
        video_other in 0u16..0x400,
        audio_doomed in 0u16..0x40,
        audio_other in 0u16..0x40,
        encoder_type in prop_oneof![-1i32..=2, any::<i32>()],
    )| {
        let script = Script {
            null, active, entry, video_doomed, video_other, audio_doomed, audio_other,
            encoder_type, ..Script::default()
        };
        prop_assert_eq!(probe(&script), 0, "{:?}", script);
    });
}
