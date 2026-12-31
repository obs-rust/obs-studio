//! Tier 3 (#6282): the verbatim C `obs_encoder_start()`, on the C decisions,
//! against the Rust export, on the same real-layout encoder, through the
//! production adapter and the same recording stand-ins for the validity
//! checks (with their debug line's names), the mutexes, `get_callback_idx()`,
//! `os_atomic_set_bool()`, `pause_reset()`, `add_connection()` and the
//! plugin's `request_keyframe()`. The call logs (each stand-in call with its
//! arguments and the encoder's callback count, paused flag, packet time count
//! and pts at that moment) and the encoder's callbacks and fields after the
//! call are compared. No intentional differences.
use core::ffi::c_void;
use obs_c_oracle::parity::cases;
use obs_output::ffi::encoder_start::obs_encoder_start;
use obs_output::ffi::output_delay::encoded_callback_t;
use proptest::prelude::*;
use std::sync::{Mutex, MutexGuard};

type StartFn = unsafe extern "C" fn(*mut c_void, encoded_callback_t, *mut c_void);

/// `struct estart_script` of `oracle/encoder_start.c`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct Script {
    encoder_null: u8,
    callback_null: u8,
    data_null: u8,
    media_null: u8,
    callbacks: u8,
    target: u8,
    encoder_type: i32,
    keyframe: u8,
}

unsafe extern "C" {
    fn oracle_encoder_start_probe(start: StartFn, script: *const Script) -> u32;
    fn oracle_encoder_start_mutants() -> u32;
    fn oracle_encoder_start_mutant_probe(index: u32, script: *const Script) -> u32;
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
    // SAFETY: the oracle owns the real-layout encoder and its callback list;
    // the stand-ins never touch a real lock, connection or plugin.
    unsafe { oracle_encoder_start_probe(obs_encoder_start, script) }
}

/// `OBS_ENCODER_AUDIO`, `OBS_ENCODER_VIDEO`, and types the setters never
/// make.
const TYPES: [i32; 5] = [0, 1, 2, -1, i32::MAX];

/// Every NULL among the encoder, the callback, the plugin data and the
/// media; 0 to 3 callbacks with every target (3 is not in the list); every
/// type; with and without `request_keyframe`.
fn grid() -> impl Iterator<Item = Script> {
    (0..16u8).flat_map(|nulls| {
        (0..4u8).flat_map(move |callbacks| {
            (0..4u8).flat_map(move |target| {
                TYPES.into_iter().flat_map(move |encoder_type| {
                    (0..2u8).map(move |keyframe| Script {
                        encoder_null: nulls & 1,
                        callback_null: (nulls >> 1) & 1,
                        data_null: (nulls >> 2) & 1,
                        media_null: nulls >> 3,
                        callbacks,
                        target,
                        encoder_type,
                        keyframe,
                    })
                })
            })
        })
    })
}

/// The one intentional difference (#8375): an encoder with media whose plugin
/// data is gone is initialized again. The C leaves it alone, and the output
/// that starts on it never gets a packet.
fn starts_without_data(script: &Script) -> bool {
    script.encoder_null == 0
        && script.callback_null == 0
        && script.data_null != 0
        && script.media_null == 0
}

#[test]
fn every_call_matches_c() {
    for script in grid().filter(|script| !starts_without_data(script)) {
        assert_eq!(probe(&script), 0, "{script:?}");
    }
}

/// The scripts left out above all differ, so none is left out in vain.
#[test]
fn an_encoder_without_data_is_initialized_again() {
    for script in grid().filter(starts_without_data) {
        assert_eq!(probe(&script), 1, "{script:?}");
    }
}

/// Each planted mutant of the original differs from it on some call of the
/// grid.
#[test]
fn planted_mutants_are_caught() {
    // SAFETY: reads a constant.
    let count = unsafe { oracle_encoder_start_mutants() };
    assert_eq!(count, 15);
    for index in 0..count {
        assert!(
            grid().any(|script| {
                let _serial = serial();
                // SAFETY: as in `probe`; the index is in range.
                let result = unsafe { oracle_encoder_start_mutant_probe(index, &script) };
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
        data_null in prop_oneof![7 => Just(0u8), 1 => Just(1u8)],
        media_null in prop_oneof![7 => Just(0u8), 1 => Just(1u8)],
        callbacks in 0u8..4,
        target in 0u8..4,
        encoder_type in any::<i32>(),
        keyframe in 0u8..2,
    ) {
        let script = Script {
            encoder_null,
            callback_null,
            data_null,
            media_null,
            callbacks,
            target,
            encoder_type,
            keyframe,
        };
        prop_assert_eq!(probe(&script), u32::from(starts_without_data(&script)), "{:?}", script);
    }
}
