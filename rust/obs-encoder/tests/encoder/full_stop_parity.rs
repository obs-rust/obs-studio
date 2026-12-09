//! Tier 3 (#6293): the verbatim C `full_stop()` against the Rust export, on
//! the same real-layout encoder and outputs, through the production adapter.
//! Every call that leaves the unit is recorded in order with what it was
//! given and the encoder's output count, callback count and failure flag at
//! that moment: `gpu_encode_available()`, the flag's store, the outputs,
//! interleaved and callbacks mutexes, `obs_output_active()`,
//! `obs_output_force_stop()`, each output's NULL packet, the callbacks' free
//! and `remove_connection()`; then the output list, callbacks and flag. No
//! intentional differences.
use core::ffi::c_void;
use obs_c_oracle::parity::cases;
use obs_encoder::ffi::full_stop::full_stop;
use proptest::prelude::*;

type FullStopFn = unsafe extern "C" fn(*mut c_void);

/// `struct fs_script` of `oracle/encoder_full_stop.c`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct Script {
    encoder_null: u8,
    gpu: u8,
    outputs: u8,
    active: u8,
    change: u8,
    callbacks: u8,
}

unsafe extern "C" {
    fn oracle_encoder_full_stop_probe(actual: FullStopFn, script: *const Script) -> u32;
    fn oracle_encoder_full_stop_mutants() -> u32;
    fn oracle_encoder_full_stop_mutant_probe(index: u32, script: *const Script) -> u32;
    fn oracle_encoder_full_stop_script_size() -> usize;
}

fn probe(script: &Script) -> u32 {
    // SAFETY: the oracle owns the real-layout encoder and outputs it passes;
    // its stand-ins record instead of locking, stopping or freeing.
    unsafe { oracle_encoder_full_stop_probe(full_stop, script) }
}

/// NULL or not, texture or raw, zero to three outputs with every active
/// mask, each list change and zero to two callbacks.
fn grid() -> impl Iterator<Item = Script> {
    (0..2u8).flat_map(|encoder_null| {
        (0..2u8).flat_map(move |gpu| {
            (0..=3u8).flat_map(move |outputs| {
                (0..1u8 << outputs).flat_map(move |active| {
                    (0..3u8).flat_map(move |change| {
                        (0..=2u8).map(move |callbacks| Script {
                            encoder_null,
                            gpu,
                            outputs,
                            active,
                            change,
                            callbacks,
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
    let size = unsafe { oracle_encoder_full_stop_script_size() };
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
    let count = unsafe { oracle_encoder_full_stop_mutants() };
    assert_eq!(count, 14);
    for index in 0..count {
        assert!(
            grid().any(|script| {
                // SAFETY: as in `probe`; the index is in range.
                let result = unsafe { oracle_encoder_full_stop_mutant_probe(index, &script) };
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
    }, |(encoder_null in 0u8..2, gpu in 0u8..2, outputs in 0u8..=3, active in 0u8..8,
         change in 0u8..3, callbacks in 0u8..=2)| {
        let script = Script { encoder_null, gpu, outputs, active, change, callbacks };
        prop_assert_eq!(probe(&script), 0, "{:?}", script);
    });
}
