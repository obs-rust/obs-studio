//! Tier 3: the verbatim C `scene_transition_active` and `source_has_audio`
//! against the Rust exports `obs_scene_transition_active_run` and
//! `obs_scene_source_has_audio_run`, called directly and through the static
//! wrappers of the production adapter, on the same real-layout source (or
//! NULL) through the same recording stand-in for `os_atomic_load_bool()`. The
//! logs (which flag was read, in order, then the answer) are compared. No
//! intentional differences.
use core::ffi::c_void;

use obs_c_oracle::parity::cases;
use obs_scene::ffi::source_predicates::{
    obs_scene_source_has_audio_run, obs_scene_transition_active_run,
};
use obs_scene::source_predicates::{SOURCE_AUDIO, SOURCE_COMPOSITE};
use proptest::prelude::*;

type PredFn = unsafe extern "C" fn(*mut c_void) -> bool;

/// `struct spred_script` of `oracle/source_predicates.c`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct Script {
    present: bool,
    audio: bool,
    video: bool,
    flags: u32,
}

unsafe extern "C" {
    fn oracle_source_predicates_probe(
        transition_active: PredFn,
        has_audio: PredFn,
        script: *const Script,
    ) -> u32;
    fn oracle_source_predicates_mutants() -> u32;
    fn oracle_source_predicates_mutant_probe(index: u32, script: *const Script) -> u32;
    fn oracle_source_predicates_flag_audio() -> u32;
    fn oracle_source_predicates_flag_composite() -> u32;
}

fn probe(script: &Script) -> u32 {
    // SAFETY: the oracle owns the real-layout source it passes, on this
    // thread only.
    unsafe {
        oracle_source_predicates_probe(
            obs_scene_transition_active_run,
            obs_scene_source_has_audio_run,
            script,
        )
    }
}

/// Every branch: NULL and present, each pair of flag values, and flags with
/// neither, either and both bits, the other bits and all of them.
fn grid() -> impl Iterator<Item = Script> {
    const FLAGS: [u32; 8] = [0, 0x2, 0x40, 0x42, 0x1, 0x4, !0x42, u32::MAX];
    [false, true].into_iter().flat_map(|present| {
        [(false, false), (true, false), (false, true), (true, true)]
            .into_iter()
            .flat_map(move |(audio, video)| {
                FLAGS.into_iter().map(move |flags| Script {
                    present,
                    audio,
                    video,
                    flags,
                })
            })
    })
}

#[test]
fn every_call_matches_c() {
    for script in grid() {
        assert_eq!(probe(&script), 0, "{script:?}");
    }
}

#[test]
fn flags_match_c() {
    // SAFETY: read constants.
    unsafe {
        assert_eq!(SOURCE_AUDIO, oracle_source_predicates_flag_audio());
        assert_eq!(SOURCE_COMPOSITE, oracle_source_predicates_flag_composite());
    }
}

/// Each planted mutant of the originals differs from them on some call of
/// the grid.
#[test]
fn planted_mutants_are_caught() {
    // SAFETY: reads a constant.
    let count = unsafe { oracle_source_predicates_mutants() };
    assert_eq!(count, 8);
    for index in 0..count {
        assert!(
            grid().any(|script| {
                // SAFETY: as in `probe`; the index is in range.
                unsafe { oracle_source_predicates_mutant_probe(index, &script) != 0 }
            }),
            "mutant {index} survived"
        );
    }
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: cases(256), failure_persistence: None,
        ..ProptestConfig::default()
    })]
    #[test]
    fn random_sources_match_c(present: bool, audio: bool, video: bool, flags: u32) {
        let script = Script { present, audio, video, flags };
        prop_assert_eq!(probe(&script), 0, "{:?}", script);
    }
}
