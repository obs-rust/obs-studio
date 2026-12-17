//! Tier 3 (#7077): the verbatim C `maybe_set_up_gpu_rescale()` against the
//! Rust export `obs_encoder_set_up_gpu_rescale()`, on the same real-layout
//! encoder and fixture core, through the production adapter. Every call that
//! leaves the unit is recorded in order with what it was given: the mixes
//! mutex's lock and unlock, `get_mix_for_video()`, `obs_encoder_set_video()`,
//! `obs_create_video_mix()` (with the video info it is given) and
//! `obs_free_video_mix()`; then the media, the original video, the lock
//! state and every mix left with its references, view and encoder-only
//! flag. No intentional differences.
use core::ffi::c_void;
use obs_c_oracle::parity::cases;
use obs_encoder::ffi::gpu_rescale_setup::obs_encoder_set_up_gpu_rescale;
use proptest::prelude::*;

type SetUpFn = unsafe extern "C" fn(*mut c_void);

/// `struct gs_script` of `oracle/encoder_gpu_rescale_setup.c`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct Script {
    media: u8,
    request: u8,
    scale: u8,
    create_fails: u8,
    racer: u8,
    mixes: u8,
    mix: [u8; 3],
}

unsafe extern "C" {
    fn oracle_encoder_gpu_rescale_setup_probe(actual: SetUpFn, script: *const Script) -> u32;
    fn oracle_encoder_gpu_rescale_setup_mutants() -> u32;
    fn oracle_encoder_gpu_rescale_setup_mutant_probe(index: u32, script: *const Script) -> u32;
    fn oracle_encoder_gpu_rescale_setup_script_size() -> usize;
}

/// A mix kind: its video (bits 0-1), another view (bit 2), bicubic (bit 3),
/// encoder-only (bit 4).
const KINDS: u8 = 32;

fn probe(script: &Script) -> u32 {
    // SAFETY: the oracle owns the real-layout encoder and core it passes;
    // its stand-ins record instead of creating or freeing.
    unsafe { oracle_encoder_gpu_rescale_setup_probe(obs_encoder_set_up_gpu_rescale, script) }
}

/// Media on the canvas or a scaled video (or none), every request and scale
/// type, creation failing or not, no racer or a racer of a few kinds, and
/// up to two mixes: the canvas mix, then any second kind.
fn grid() -> impl Iterator<Item = Script> {
    let mixes = std::iter::once((0u8, [0u8; 3]))
        .chain((0..KINDS).map(|a| (1, [a, 0, 0])))
        .chain((0..KINDS).map(|b| (2, [0, b, 0])))
        .chain((0..KINDS).map(|b| (2, [16 | 1, b, 0])));
    mixes.flat_map(|(count, mix)| {
        (0..3u8).flat_map(move |media| {
            (0..4u8).flat_map(move |request| {
                (0..3u8).flat_map(move |scale| {
                    [0u8, 1, 2, 10, 18].into_iter().flat_map(move |racer| {
                        (0..2u8).map(move |create_fails| Script {
                            media,
                            request,
                            scale,
                            create_fails,
                            racer,
                            mixes: count,
                            mix,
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
    let size = unsafe { oracle_encoder_gpu_rescale_setup_script_size() };
    assert_eq!(size, size_of::<Script>());
}

#[test]
fn every_call_matches_c() {
    for script in grid() {
        assert_eq!(probe(&script), 0, "{script:?}");
    }
}

/// Each planted mutant of the original differs from it on some call of the
/// grid.
#[test]
fn planted_mutants_are_caught() {
    // SAFETY: reads a constant.
    let count = unsafe { oracle_encoder_gpu_rescale_setup_mutants() };
    assert_eq!(count, 15);
    for index in 0..count {
        assert!(
            grid().any(|script| {
                // SAFETY: as in `probe`; the index is in range.
                let result =
                    unsafe { oracle_encoder_gpu_rescale_setup_mutant_probe(index, &script) };
                result & 1 != 0
            }),
            "mutant {index} survived"
        );
    }
}

#[test]
fn random_calls_match_c() {
    proptest!(ProptestConfig {
        cases: cases(256), failure_persistence: None,
        ..ProptestConfig::default()
    }, |(media in 0u8..=4, request in 0u8..4, scale in 0u8..3, create_fails in 0u8..2,
         racer in 0u8..=KINDS, mixes in 0u8..=3,
         a in 0u8..KINDS, b in 0u8..KINDS, c in 0u8..KINDS)| {
        let script = Script { media, request, scale, create_fails, racer, mixes, mix: [a, b, c] };
        prop_assert_eq!(probe(&script), 0, "{:?}", script);
    });
}
