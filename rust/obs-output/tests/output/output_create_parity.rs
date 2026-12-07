//! Tier 3 (#6268): the verbatim C `obs_output_create()` against the Rust
//! export, through the production adapter, over the same stand-ins. Every
//! call that leaves the unit is recorded in order with what it was given:
//! the type lookup, the allocation, every mutex and event init with its
//! field, the context init with every argument, the signal table, the
//! event signal, the id copy, the module lookup, core video and audio, the
//! defaults, `rand_float()`, the control block, the serial, the list
//! insertion, the plugin's create (with the output's state at that moment),
//! the failure path's destroy and every log line (level and text); then the
//! returned pointer and the output's fields. No intentional differences.
use core::ffi::{c_char, c_void};
use obs_c_oracle::parity::cases;
use obs_output::ffi::output_create::obs_output_create;
use proptest::prelude::*;

type CreateFn =
    unsafe extern "C" fn(*const c_char, *const c_char, *mut c_void, *mut c_void) -> *mut c_void;

/// `struct oc_script` of `oracle/output_create.c`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct Script {
    registered: u8,
    encoded: u8,
    defaults: u8,
    data: u8,
    /// 0: nothing fails; 1-4: the interleaved, delay, pause and packet
    /// callback mutexes; 5: the stopping event; 6: the context; 7: the
    /// reconnect event.
    fail: u8,
    settings: u8,
    hotkey: u8,
    spare: u8,
    rand_bits: u32,
    spare2: u32,
}

unsafe extern "C" {
    fn oracle_output_create_probe(actual: CreateFn, script: *const Script) -> u32;
    fn oracle_output_create_mutants() -> u32;
    fn oracle_output_create_mutant_probe(index: u32, script: *const Script) -> u32;
    fn oracle_output_create_script_size() -> usize;
}

// The probes swap the process-wide log handler, which a probe in any other
// module of this binary can swap back mid-call, so every test here runs
// alone in its own process (`super::isolated`).
fn probe(script: &Script) -> u32 {
    // SAFETY: the oracle passes its own id, name and stand-in settings, and
    // its stand-ins allocate, record and free.
    unsafe { oracle_output_create_probe(obs_output_create, script) }
}

/// `rand_float(0)` results: zero, the ends of its range, a fraction.
const RANDS: [f32; 4] = [0.0, 1.0, -1.0, 0.337];

/// Every combination of the six flags, every failure point and each
/// random value.
fn grid() -> impl Iterator<Item = Script> {
    (0..64u8).flat_map(|bits| {
        (0..8u8).flat_map(move |fail| {
            RANDS.into_iter().map(move |rand| Script {
                registered: bits & 1,
                encoded: (bits >> 1) & 1,
                defaults: (bits >> 2) & 1,
                data: (bits >> 3) & 1,
                settings: (bits >> 4) & 1,
                hotkey: (bits >> 5) & 1,
                fail,
                rand_bits: rand.to_bits(),
                ..Script::default()
            })
        })
    })
}

#[test]
fn script_layout_matches_c() {
    // SAFETY: reads a constant.
    let size = unsafe { oracle_output_create_script_size() };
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
    let count = unsafe { oracle_output_create_mutants() };
    assert_eq!(count, 16);
    for index in 0..count {
        assert!(
            grid().any(|script| {
                // SAFETY: as in `probe`; the index is in range.
                let result = unsafe { oracle_output_create_mutant_probe(index, &script) };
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
        bits in 0u8..64,
        fail in 0u8..8,
        rand in -1.0f32..=1.0,
    )| {
        let script = Script {
            registered: bits & 1,
            encoded: (bits >> 1) & 1,
            defaults: (bits >> 2) & 1,
            data: (bits >> 3) & 1,
            settings: (bits >> 4) & 1,
            hotkey: (bits >> 5) & 1,
            fail,
            rand_bits: rand.to_bits(),
            ..Script::default()
        };
        prop_assert_eq!(probe(&script), 0, "{:?}", script);
    });
}
