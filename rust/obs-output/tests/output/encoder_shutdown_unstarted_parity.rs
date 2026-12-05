//! Tier 3 (#6193): the verbatim C `obs_encoder_shutdown_unstarted()`, on the
//! C decisions, against the Rust export, on the same real-layout encoder,
//! through the production adapter and the same recording stand-ins for both
//! mutexes, `obs_output_needs_encoders()` and `obs_encoder_shutdown()`. The
//! call logs (each stand-in call with its arguments and the encoder's
//! initialized flag and output count at that moment) and the encoder's
//! fields after the call are compared. No intentional differences.
use core::ffi::c_void;
use obs_c_oracle::parity::cases;
use obs_output::ffi::encoder_shutdown_unstarted::obs_encoder_shutdown_unstarted;
use proptest::prelude::*;
use std::sync::{Mutex, MutexGuard};

type ShutdownFn = unsafe extern "C" fn(*mut c_void);

/// `struct su_script` of `oracle/encoder_shutdown_unstarted.c`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct Script {
    outputs_result: i32,
    init_result: i32,
    active: u8,
    initialized: u8,
    outputs: u8,
    needs: u8,
    grow: u8,
}

unsafe extern "C" {
    fn oracle_encoder_shutdown_unstarted_probe(shutdown: ShutdownFn, script: *const Script) -> u32;
    fn oracle_encoder_shutdown_unstarted_mutants() -> u32;
    fn oracle_encoder_shutdown_unstarted_mutant_probe(index: u32, script: *const Script) -> u32;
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
    // SAFETY: the oracle owns the real-layout encoder and the stand-in
    // outputs it lists; the stand-ins never touch a real lock, encoder
    // instance or output.
    unsafe { oracle_encoder_shutdown_unstarted_probe(obs_encoder_shutdown_unstarted, script) }
}

/// Free, busy and unusual try results for each mutex; every active and
/// initialized state; 0 to 3 outputs with every needs mask; a list that grows
/// while the walk asks, or not.
fn grid() -> impl Iterator<Item = Script> {
    const RESULTS: [i32; 4] = [0, 16, -1, i32::MIN];
    RESULTS.into_iter().flat_map(|outputs_result| {
        RESULTS.into_iter().flat_map(move |init_result| {
            (0..4u8).flat_map(move |flags| {
                (0..4u8).flat_map(move |outputs| {
                    (0..16u8).flat_map(move |needs| {
                        (0..2u8).map(move |grow| Script {
                            outputs_result,
                            init_result,
                            active: flags & 1,
                            initialized: flags >> 1,
                            outputs,
                            needs,
                            grow,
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
    let count = unsafe { oracle_encoder_shutdown_unstarted_mutants() };
    assert_eq!(count, 10);
    for index in 0..count {
        assert!(
            grid().any(|script| {
                let _serial = serial();
                // SAFETY: as in `probe`; the index is in range.
                let result =
                    unsafe { oracle_encoder_shutdown_unstarted_mutant_probe(index, &script) };
                result & 1 != 0
            }),
            "mutant {index} survived"
        );
    }
}

/// Mostly a free mutex, so most calls get past both tries.
fn try_result() -> impl Strategy<Value = i32> {
    prop_oneof![3 => Just(0), 1 => any::<i32>()]
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: cases(256), failure_persistence: None,
        ..ProptestConfig::default()
    })]
    #[test]
    fn random_calls_match_c(
        outputs_result in try_result(),
        init_result in try_result(),
        active in 0u8..2,
        initialized in 0u8..2,
        outputs in 0u8..4,
        needs in any::<u8>(),
        grow in 0u8..2,
    ) {
        let script = Script {
            outputs_result,
            init_result,
            active,
            initialized,
            outputs,
            needs,
            grow,
        };
        prop_assert_eq!(probe(&script), 0, "{:?}", script);
    }
}
