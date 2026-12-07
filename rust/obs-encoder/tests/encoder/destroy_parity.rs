//! Tier 3 (#6271): the verbatim C `obs_encoder_destroy()` against the Rust
//! export, on the same real-layout encoder, through the production adapter.
//! Every call that leaves the unit is recorded in order with what it was
//! given: the outputs mutex's lock and unlock, each output's removal (with
//! the output, the encoder, the mutex state and the list's length), the
//! "destroyed" line (level and text), the group change, the audio buffers,
//! the plugin's destroy (with the list's length and the mutex, group and
//! core list state), every free with its field; then the mutex, group and
//! core list state. No intentional differences.
use core::ffi::c_void;
use obs_c_oracle::parity::cases;
use obs_encoder::ffi::destroy::obs_encoder_destroy;
use proptest::prelude::*;

type DestroyFn = unsafe extern "C" fn(*mut c_void);

/// `struct ed_script` of `oracle/encoder_destroy.c`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct Script {
    null: u8,
    data: u8,
    owns_id: u8,
    error: u8,
    fps: u8,
    outputs: u8,
    shrink: u8,
    grouped: u8,
}

unsafe extern "C" {
    fn oracle_encoder_destroy_probe(actual: DestroyFn, script: *const Script) -> u32;
    fn oracle_encoder_destroy_mutants() -> u32;
    fn oracle_encoder_destroy_mutant_probe(index: u32, script: *const Script) -> u32;
    fn oracle_encoder_destroy_script_size() -> usize;
}

// The probes swap the process-wide log handler, which a probe in any other
// module of this binary can swap back mid-call, so every test here runs
// alone in its own process (`super::isolated`).
fn probe(script: &Script) -> u32 {
    // SAFETY: the oracle owns the real-layout encoder it passes; its
    // stand-ins record instead of freeing.
    unsafe { oracle_encoder_destroy_probe(obs_encoder_destroy, script) }
}

fn script(bits: u8, outputs: u8) -> Script {
    Script {
        null: bits & 1,
        data: (bits >> 1) & 1,
        owns_id: (bits >> 2) & 1,
        error: (bits >> 3) & 1,
        fps: (bits >> 4) & 1,
        shrink: (bits >> 5) & 1,
        grouped: (bits >> 6) & 1,
        outputs,
    }
}

/// Every combination of the seven flags, over zero to four outputs.
fn grid() -> impl Iterator<Item = Script> {
    (0..128u8).flat_map(|bits| (0..=4u8).map(move |outputs| script(bits, outputs)))
}

#[test]
fn script_layout_matches_c() {
    // SAFETY: reads a constant.
    let size = unsafe { oracle_encoder_destroy_script_size() };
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
    let count = unsafe { oracle_encoder_destroy_mutants() };
    assert_eq!(count, 18);
    for index in 0..count {
        assert!(
            grid().any(|script| {
                // SAFETY: as in `probe`; the index is in range.
                let result = unsafe { oracle_encoder_destroy_mutant_probe(index, &script) };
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
    }, |(bits in 0u8..128, outputs in 0u8..=4)| {
        let script = script(bits, outputs);
        prop_assert_eq!(probe(&script), 0, "{:?}", script);
    });
}
