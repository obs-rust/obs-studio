//! Tier 3 (#6329): the verbatim C `obs_encoder_update()`, on the C
//! reconfigure decision, against the Rust export, on the same real-layout
//! encoder and group with real settings, through the production adapter and
//! the same recording stand-ins for the group mutex, the reconfigure copies
//! and the plugin's callback (which may update the encoder again). The call
//! logs (each stand-in call with its arguments and the encoder's and group's
//! fields at that moment) and the fields after the call are compared, and so
//! is the NULL encoder's log line. No intentional differences.
use core::ffi::c_void;
use obs_c_oracle::parity::cases;
use obs_output::ffi::encoder_update::obs_encoder_update;
use obs_util::ffi::base::{base_get_log_handler, base_set_log_handler};
use proptest::prelude::*;
use std::sync::{Mutex, MutexGuard};

type UpdateFn = unsafe extern "C" fn(*mut c_void, *mut c_void);
type GetLog = unsafe extern "C" fn(*mut *mut c_void, *mut *mut c_void);
type SetLog = unsafe extern "C" fn(*mut c_void, *mut c_void);

/// `struct eu_script` of `oracle/encoder_update.c`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct Script {
    data: u8,
    update: u8,
    active: u8,
    group: u8,
    requested: u8,
    reenter: u8,
    null_settings: u8,
    again: u8,
    bitrate: i64,
    encoders: u64,
    last_handled: u64,
    request: u64,
    updated: u32,
    reconfigured: u32,
}

unsafe extern "C" {
    fn oracle_encoder_update_probe(update: UpdateFn, script: *const Script) -> u32;
    fn oracle_encoder_update_mutants() -> u32;
    fn oracle_encoder_update_mutant_probe(index: u32, script: *const Script) -> u32;
    fn oracle_encoder_update_script_size() -> usize;
    fn oracle_encoder_update_logs(update: UpdateFn, get_log: GetLog, set_log: SetLog) -> bool;
}

/// The oracle keeps its run in thread-local state, but the log probe swaps
/// the process-wide log handler; one probe at a time keeps the module's
/// tests independent of the harness's threads.
static ORACLE: Mutex<()> = Mutex::new(());

fn serial() -> MutexGuard<'static, ()> {
    ORACLE.lock().unwrap_or_else(|e| e.into_inner())
}

fn probe(script: &Script) -> u32 {
    let _serial = serial();
    // SAFETY: the oracle owns the real-layout encoder, group and settings;
    // the stand-ins never touch a real lock or plugin.
    unsafe { oracle_encoder_update_probe(obs_encoder_update, script) }
}

/// Each gate on and off, active or not, grouped or not, with a first,
/// pending (this encoder behind or caught up) and completed group request,
/// NULL or real incoming settings, and a re-entrant callback.
fn grid() -> impl Iterator<Item = Script> {
    // (request, last_handled, reconfigured): first; pending, this encoder
    // behind; pending, caught up; completed.
    const GROUP: [(u64, u64, u32); 4] = [(0, 0, 1), (4, 3, 1), (4, 4, 1), (4, 4, 2)];
    (0..32u8).flat_map(|bits| {
        GROUP
            .into_iter()
            .flat_map(move |(request, last_handled, reconfigured)| {
                (0..2u8).flat_map(move |null_settings| {
                    (0..2u8).map(move |reenter| Script {
                        data: bits & 1,
                        update: (bits >> 1) & 1,
                        active: (bits >> 2) & 1,
                        group: (bits >> 3) & 1,
                        requested: (bits >> 4) & 1,
                        reenter,
                        null_settings,
                        again: 0,
                        bitrate: 2000,
                        encoders: 2,
                        last_handled,
                        request,
                        updated: 2,
                        reconfigured,
                    })
                })
            })
    })
}

#[test]
fn script_layout_matches_c() {
    // SAFETY: reads a constant.
    let size = unsafe { oracle_encoder_update_script_size() };
    assert_eq!(size, size_of::<Script>());
}

#[test]
fn every_call_matches_c() {
    for script in grid() {
        assert_eq!(probe(&script), 0, "{script:?}");
    }
}

#[test]
fn null_encoder_logs_like_c() {
    let _serial = serial();
    // SAFETY: the probe restores the handler it swapped; a NULL encoder
    // reads nothing.
    let same = unsafe {
        oracle_encoder_update_logs(
            obs_encoder_update,
            base_get_log_handler,
            base_set_log_handler,
        )
    };
    assert!(same);
}

/// Each planted mutant of the original differs from it on some call of the
/// grid.
#[test]
fn planted_mutants_are_caught() {
    // SAFETY: reads a constant.
    let count = unsafe { oracle_encoder_update_mutants() };
    assert_eq!(count, 12);
    for index in 0..count {
        assert!(
            grid().any(|script| {
                let _serial = serial();
                // SAFETY: as in `probe`; the index is in range.
                let result = unsafe { oracle_encoder_update_mutant_probe(index, &script) };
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
        gates in any::<u8>(),
        reenter in 0u8..2,
        null_settings in 0u8..2,
        bitrate in any::<i64>(),
        encoders in 0u64..5,
        last_handled in 0u64..6,
        request in prop_oneof![0u64..6, Just(u64::MAX)],
        updated in any::<u32>(),
        reconfigured in 0u32..5,
    ) {
        let script = Script {
            data: gates & 1,
            update: (gates >> 1) & 1,
            active: (gates >> 2) & 1,
            group: (gates >> 3) & 1,
            requested: (gates >> 4) & 1,
            again: (gates >> 5) & 1,
            reenter,
            null_settings,
            bitrate,
            encoders,
            last_handled,
            request,
            updated,
            reconfigured,
        };
        prop_assert_eq!(probe(&script), 0, "{:?}", script);
    }
}
