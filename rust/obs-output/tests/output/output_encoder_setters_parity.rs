//! Tier 3 (#6200): the verbatim C `obs_output_set_video_encoder2()`,
//! `obs_output_set_video_encoder()` and `obs_output_set_audio_encoder()`
//! against the Rust exports, on the same real-layout output and encoders,
//! through the production adapter and the same recording stand-ins for the
//! encoder reference counting, the output links, the caption tracks and the
//! scaled size. The call logs (each stand-in call with its arguments and the
//! output's slots and caption tracks at that moment, each log line's level
//! and text) and the output's fields after the call are compared. No
//! intentional differences.
use core::ffi::c_void;
use obs_c_oracle::parity::cases;
use obs_output::ffi::output_encoder_setters::{
    obs_output_set_audio_encoder, obs_output_set_video_encoder, obs_output_set_video_encoder2,
};
use proptest::prelude::*;

type SetFn = unsafe extern "C" fn(*mut c_void, *mut c_void);
type SetIdxFn = unsafe extern "C" fn(*mut c_void, *mut c_void, usize);

const ENCODED: u32 = 1 << 2;
const VIDEO: u32 = 1 << 0;
const AUDIO: u32 = 1 << 1;
const MULTI_AUDIO: u32 = 1 << 4;
const MULTI_VIDEO: u32 = 1 << 6;

/// `struct es_script` of `oracle/output_encoder_setters.c`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct Script {
    entry: u8,
    null: u8,
    active: u8,
    next: u8,
    old: u8,
    dying: u8,
    caption: u8,
    flags: u32,
    kind4: i32,
    idx: u64,
    scaled_width: u32,
    scaled_height: u32,
}

unsafe extern "C" {
    fn oracle_output_encoder_setters_probe(
        video: SetFn,
        video2: SetIdxFn,
        audio: SetIdxFn,
        script: *const Script,
    ) -> u32;
    fn oracle_output_encoder_setters_mutants() -> u32;
    fn oracle_output_encoder_setters_mutant_probe(index: u32, script: *const Script) -> u32;
}

// The probes swap the process-wide log handler, which a probe in any other
// module of this binary can swap back mid-call, so every test here runs
// alone in its own process (`super::isolated`).
fn probe(script: &Script) -> u32 {
    // SAFETY: the oracle owns the real-layout output and encoders it
    // passes; the stand-ins never touch a real encoder or caption track.
    unsafe {
        oracle_output_encoder_setters_probe(
            obs_output_set_video_encoder,
            obs_output_set_video_encoder2,
            obs_output_set_audio_encoder,
            script,
        )
    }
}

/// Every entry; a NULL output; raw, video-only, audio-only, both and
/// multitrack flags; active or not; indexes in and out of range; every
/// encoder passed and held (types video, video, audio, unknown), with and
/// without a dying encoder and a caption track; scaled sizes with neither,
/// one or both axes set.
fn grid() -> impl Iterator<Item = Script> {
    let flags = [
        VIDEO | AUDIO,
        ENCODED | VIDEO,
        ENCODED | AUDIO,
        ENCODED | VIDEO | AUDIO,
        ENCODED | VIDEO | AUDIO | MULTI_VIDEO | MULTI_AUDIO,
    ];
    (0..3u8)
        .flat_map(move |entry| {
            (0..2u8).flat_map(move |null| {
                flags.into_iter().flat_map(move |flags| {
                    (0..2u8).flat_map(move |active| {
                        [0u64, 1, 5, 9, 10].into_iter().flat_map(move |idx| {
                            (0..5u8).flat_map(move |next| {
                                (0..5u8).flat_map(move |old| {
                                    [0u8, 0b0001, 0b0100].into_iter().flat_map(move |dying| {
                                        (0..2u8).flat_map(move |caption| {
                                            [(0u32, 0u32), (1280, 0), (1280, 720)].into_iter().map(
                                                move |(scaled_width, scaled_height)| Script {
                                                    entry,
                                                    null,
                                                    active,
                                                    next,
                                                    old,
                                                    dying,
                                                    caption,
                                                    flags,
                                                    kind4: 5,
                                                    idx,
                                                    scaled_width,
                                                    scaled_height,
                                                },
                                            )
                                        })
                                    })
                                })
                            })
                        })
                    })
                })
            })
        })
        // A NULL output and the refusals before the slots ignore the rest.
        .filter(|s| s.null == 0 || (s.next == 0 && s.old == 0 && s.dying == 0 && s.caption == 0))
        .filter(|s| s.entry != 0 || s.idx == 0)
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
    let count = unsafe { oracle_output_encoder_setters_mutants() };
    assert_eq!(count, 11);
    for index in 0..count {
        assert!(
            grid().any(|script| {
                // SAFETY: as in `probe`; the index is in range.
                let result = unsafe { oracle_output_encoder_setters_mutant_probe(index, &script) };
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
        entry in 0u8..3,
        null in 0u8..2,
        active in 0u8..2,
        next in 0u8..5,
        old in 0u8..5,
        dying in 0u8..16,
        caption in 0u8..2,
        flags in any::<u32>(),
        kind4 in any::<i32>(),
        idx in prop_oneof![0u64..12, any::<u64>()],
        scaled_width in prop_oneof![Just(0u32), any::<u32>()],
        scaled_height in prop_oneof![Just(0u32), any::<u32>()],
    )| {
        let script = Script {
            entry,
            null,
            active,
            next,
            old,
            dying,
            caption,
            flags,
            kind4,
            idx,
            scaled_width,
            scaled_height,
        };
        prop_assert_eq!(probe(&script), 0, "{:?}", script);
    });
}
