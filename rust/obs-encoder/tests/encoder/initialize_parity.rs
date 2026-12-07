//! Tier 3 (#6285): the verbatim C `obs_encoder_initialize()` against the
//! Rust export, on the same real-layout encoder, through the production
//! adapter and the hybrid reroute flag. Every call that leaves the unit is
//! recorded in order with what it was given: the init mutex's lock and
//! unlock, each log line's level and text, the shutdown, the GPU rescale
//! setup, the GPU texture check, the plugin's create (with its settings,
//! whether reroute was allowed and whether info was restored), the video
//! output info read, the last error's text and the audio buffers' setup;
//! then the result, data, initialized, info and both reroute flags. No
//! intentional differences.
use core::ffi::c_void;
use obs_c_oracle::parity::cases;
use obs_encoder::ffi::initialize::obs_encoder_initialize;
use proptest::prelude::*;

type InitializeFn = unsafe extern "C" fn(*mut c_void) -> bool;

/// `struct ei_script` of `oracle/encoder_initialize.c`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct Script {
    media: u8,
    active: u8,
    initialized: u8,
    create: u8,
    reroute: u8,
    orig_type: u8,
    encode: u8,
    gpu: u8,
    shutdown_restores: u8,
}

unsafe extern "C" {
    fn oracle_encoder_initialize_probe(actual: InitializeFn, script: *const Script) -> u32;
    fn oracle_encoder_initialize_null_probe(actual: InitializeFn) -> u32;
    fn oracle_encoder_initialize_mutants() -> u32;
    fn oracle_encoder_initialize_mutant_probe(index: u32, script: *const Script) -> u32;
    fn oracle_encoder_initialize_script_size() -> usize;
}

fn probe(script: &Script) -> u32 {
    // SAFETY: the oracle owns the real-layout encoder it passes; its
    // stand-ins record instead of acting.
    unsafe { oracle_encoder_initialize_probe(obs_encoder_initialize, script) }
}

/// Every media, create, reroute and original type, with every flag.
fn grid() -> impl Iterator<Item = Script> {
    (0..3u8).flat_map(|media| {
        (0..3u8).flat_map(move |create| {
            (0..4u8).flat_map(move |reroute| {
                (0..3u8).flat_map(move |orig_type| {
                    (0..32u8).map(move |bits| Script {
                        media,
                        active: bits & 1,
                        initialized: (bits >> 1) & 1,
                        create,
                        reroute,
                        orig_type,
                        encode: (bits >> 2) & 1,
                        gpu: (bits >> 3) & 1,
                        shutdown_restores: (bits >> 4) & 1,
                    })
                })
            })
        })
    })
}

#[test]
fn script_layout_matches_c() {
    // SAFETY: reads a constant.
    let size = unsafe { oracle_encoder_initialize_script_size() };
    assert_eq!(size, size_of::<Script>());
}

#[test]
fn null_encoder_is_refused_by_both() {
    // SAFETY: both sides return before touching the NULL encoder.
    assert_eq!(
        unsafe { oracle_encoder_initialize_null_probe(obs_encoder_initialize) },
        0
    );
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
    let count = unsafe { oracle_encoder_initialize_mutants() };
    assert_eq!(count, 16);
    for index in 0..count {
        assert!(
            grid().any(|script| {
                // SAFETY: as in `probe`; the index is in range.
                let result = unsafe { oracle_encoder_initialize_mutant_probe(index, &script) };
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
    }, |(media in 0u8..=3, create in 0u8..=3, reroute in 0u8..=4,
         orig_type in 0u8..=3, bits in any::<u8>())| {
        let script = Script {
            media,
            active: bits & 1,
            initialized: (bits >> 1) & 1,
            create,
            reroute,
            orig_type,
            encode: (bits >> 2) & 1,
            gpu: (bits >> 3) & 1,
            shutdown_restores: (bits >> 4) & 1,
        };
        prop_assert_eq!(probe(&script), 0, "{:?}", script);
    });
}
