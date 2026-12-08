//! Tier 3 (#6307): the verbatim C `add_connection()`, on the C decisions,
//! against the Rust export, on the same real-layout encoder and group,
//! through the production adapter and the same recording stand-ins for the
//! info getters (with the info each is handed), the media calls (with the
//! info, divisor and callback each passes), the GPU test and start, the
//! group mutex, `add_ready_encoder_group()` and the active flag's store. The
//! call logs (each stand-in call with its arguments and the encoder's and
//! group's fields at that moment) and the fields after the call are
//! compared. No intentional differences.
use core::ffi::c_void;
use obs_c_oracle::parity::cases;
use obs_output::ffi::encoder_add_connection::add_connection;
use proptest::prelude::*;
use std::sync::{Mutex, MutexGuard};

type AddFn = unsafe extern "C" fn(*mut c_void);

/// `struct ac_script` of `oracle/encoder_add_connection.c`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct Script {
    encoder_type: u8,
    gpu: u8,
    group: u8,
    pad: u8,
    started: u32,
    lcm: u32,
    encoders: u32,
    divisor: u32,
}

unsafe extern "C" {
    fn oracle_encoder_add_connection_probe(add: AddFn, script: *const Script) -> u32;
    fn oracle_encoder_add_connection_mutants() -> u32;
    fn oracle_encoder_add_connection_mutant_probe(index: u32, script: *const Script) -> u32;
    fn oracle_encoder_add_connection_script_size() -> usize;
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
    // SAFETY: the oracle owns the real-layout encoder and group; the
    // stand-ins never touch a real lock, media, GPU thread or core list.
    unsafe { oracle_encoder_add_connection_probe(add_connection, script) }
}

/// Audio, video and an unknown type; GPU or not; with and without a group,
/// with an unset, 1, 2 or 4 LCM, 0 to 3 encoders started of 1 to 3, and
/// divisors 1 to 3. The C `lcm()` divides by a 0 divisor, so none is 0.
fn grid() -> impl Iterator<Item = Script> {
    (0..3u8).flat_map(|encoder_type| {
        (0..2u8).flat_map(move |gpu| {
            (0..2u8).flat_map(move |group| {
                [0u32, 1, 2, 4].into_iter().flat_map(move |lcm| {
                    (0..4u32).flat_map(move |started| {
                        (1..4u32).flat_map(move |encoders| {
                            (1..4u32).map(move |divisor| Script {
                                encoder_type,
                                gpu,
                                group,
                                pad: 0,
                                started,
                                lcm,
                                encoders,
                                divisor,
                            })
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
    let size = unsafe { oracle_encoder_add_connection_script_size() };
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
    let count = unsafe { oracle_encoder_add_connection_mutants() };
    assert_eq!(count, 15);
    for index in 0..count {
        assert!(
            grid().any(|script| {
                let _serial = serial();
                // SAFETY: as in `probe`; the index is in range.
                let result = unsafe { oracle_encoder_add_connection_mutant_probe(index, &script) };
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
        encoder_type in any::<u8>(),
        gpu in 0u8..2,
        group in 0u8..2,
        started in any::<u32>(),
        lcm in 0u32..=46_340,
        encoders in 0u32..64,
        divisor in 1u32..=46_340,
    ) {
        // Both below sqrt(INT_MAX): the C lcm() multiplies in int.
        let script = Script {
            encoder_type,
            gpu,
            group,
            pad: 0,
            started,
            lcm,
            encoders,
            divisor,
        };
        prop_assert_eq!(probe(&script), 0, "{:?}", script);
    }
}
