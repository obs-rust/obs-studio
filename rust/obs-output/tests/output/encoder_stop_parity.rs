//! Tier 3 (#6277): the verbatim C `obs_encoder_stop()`, on the C decisions,
//! against the Rust export, on the same real-layout encoder and groups,
//! through the production adapter and the same recording stand-ins for the
//! validity checks (with their debug line's names), the mutexes,
//! `get_callback_idx()`, `remove_connection()` and
//! `obs_encoder_group_actually_destroy()`. The call logs (each stand-in call
//! with its arguments and the encoder's callback count and group at that
//! moment) and the encoder's and groups' fields after the call are compared.
//! No intentional differences.
use core::ffi::c_void;
use obs_c_oracle::parity::cases;
use obs_output::ffi::encoder_stop::obs_encoder_stop;
use obs_output::ffi::output_delay::encoded_callback_t;
use proptest::prelude::*;
use std::sync::{Mutex, MutexGuard};

type StopFn = unsafe extern "C" fn(*mut c_void, encoded_callback_t, *mut c_void);

/// `struct es_script` of `oracle/encoder_stop.c`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct Script {
    encoder_null: u8,
    callback_null: u8,
    callbacks: u8,
    target: u8,
    group: u8,
    destroy_on_stop: u8,
    started: u32,
    regroup: u8,
}

unsafe extern "C" {
    fn oracle_encoder_stop_probe(stop: StopFn, script: *const Script) -> u32;
    fn oracle_encoder_stop_mutants() -> u32;
    fn oracle_encoder_stop_mutant_probe(index: u32, script: *const Script) -> u32;
}

/// The oracle keeps its run in thread-local state, but the mutant probe and
/// the export probe share the stand-ins; one probe at a time keeps the
/// module's tests independent of the harness's threads.
static ORACLE: Mutex<()> = Mutex::new(());

fn serial() -> MutexGuard<'static, ()> {
    ORACLE.lock().unwrap_or_else(|e| e.into_inner())
}

fn probe(script: &Script) -> u32 {
    let _serial = serial();
    // SAFETY: the oracle owns the real-layout encoder, its callback list and
    // both groups; the stand-ins never touch a real lock, connection or
    // group destruction.
    unsafe { oracle_encoder_stop_probe(obs_encoder_stop, script) }
}

/// NULL encoder or callback; 0 to 3 callbacks with every target (3 is not
/// in the list); with and without a group, marked to go or not, with 0 to 2
/// encoders started; every remove_connection() effect.
fn grid() -> impl Iterator<Item = Script> {
    (0..4u8).flat_map(|nulls| {
        (0..4u8).flat_map(move |callbacks| {
            (0..4u8).flat_map(move |target| {
                (0..4u8).flat_map(move |group| {
                    (0..3u32).flat_map(move |started| {
                        (0..4u8).map(move |regroup| Script {
                            encoder_null: nulls & 1,
                            callback_null: nulls >> 1,
                            callbacks,
                            target,
                            group: group & 1,
                            destroy_on_stop: group >> 1,
                            started,
                            regroup,
                        })
                    })
                })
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

/// Each planted mutant of the original differs from it on some call of the
/// grid.
#[test]
fn planted_mutants_are_caught() {
    // SAFETY: reads a constant.
    let count = unsafe { oracle_encoder_stop_mutants() };
    assert_eq!(count, 13);
    for index in 0..count {
        assert!(
            grid().any(|script| {
                let _serial = serial();
                // SAFETY: as in `probe`; the index is in range.
                let result = unsafe { oracle_encoder_stop_mutant_probe(index, &script) };
                result & 1 != 0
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
    fn random_calls_match_c(
        encoder_null in prop_oneof![7 => Just(0u8), 1 => Just(1u8)],
        callback_null in prop_oneof![7 => Just(0u8), 1 => Just(1u8)],
        callbacks in 0u8..4,
        target in 0u8..4,
        group in 0u8..2,
        destroy_on_stop in 0u8..2,
        started in any::<u32>(),
        regroup in 0u8..4,
    ) {
        let script = Script {
            encoder_null,
            callback_null,
            callbacks,
            target,
            group,
            destroy_on_stop,
            started,
            regroup,
        };
        prop_assert_eq!(probe(&script), 0, "{:?}", script);
    }
}
