//! Tier 3 (#6221): the verbatim C `obs_output_force_stop()` against the Rust
//! export, on the same real-layout output with a real stopping event, through
//! the production adapter. The log lines (level and text), the "stopping"
//! signal with the stop code it sees, the stop with its force flag,
//! timestamp and stop code, and the stop code and stopping state after the
//! call are compared. No intentional differences.
use core::ffi::c_void;
use obs_c_oracle::parity::cases;
use obs_output::ffi::output_force_stop::obs_output_force_stop;
use proptest::prelude::*;
use std::sync::{Mutex, MutexGuard};

type StopFn = unsafe extern "C" fn(*mut c_void);

/// `struct fs_script` of `oracle/output_force_stop.c`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct Script {
    null: u8,
    in_progress: u8,
    spare: u16,
    stop_code: i32,
}

unsafe extern "C" {
    fn oracle_output_force_stop_probe(actual: StopFn, script: *const Script) -> u32;
    fn oracle_output_force_stop_mutants() -> u32;
    fn oracle_output_force_stop_mutant_probe(index: u32, script: *const Script) -> u32;
}

/// The probes swap the process-wide log handler around each call, so this
/// module's tests run them one at a time.
static ORACLE: Mutex<()> = Mutex::new(());

fn serial() -> MutexGuard<'static, ()> {
    ORACLE.lock().unwrap_or_else(|e| e.into_inner())
}

fn probe(script: &Script) -> u32 {
    let _serial = serial();
    // SAFETY: the oracle owns the real-layout output it passes.
    unsafe { oracle_output_force_stop_probe(obs_output_force_stop, script) }
}

/// A NULL output and a live one; a stop in progress or not; every
/// `OBS_OUTPUT_*` code (0 to -8) and the extremes.
fn grid() -> impl Iterator<Item = Script> {
    (0..2u8).flat_map(|null| {
        (0..2u8).flat_map(move |in_progress| {
            (-8..=1)
                .chain([i32::MIN, i32::MAX])
                .map(move |stop_code| Script {
                    null,
                    in_progress,
                    stop_code,
                    ..Script::default()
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
    let count = unsafe { oracle_output_force_stop_mutants() };
    assert_eq!(count, 8);
    for index in 0..count {
        assert!(
            grid().any(|script| {
                let _serial = serial();
                // SAFETY: as in `probe`; the index is in range.
                let result = unsafe { oracle_output_force_stop_mutant_probe(index, &script) };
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
        null in 0u8..2,
        in_progress in 0u8..2,
        stop_code in any::<i32>(),
    ) {
        let script = Script { null, in_progress, stop_code, ..Script::default() };
        prop_assert_eq!(probe(&script), 0, "{:?}", script);
    }
}
