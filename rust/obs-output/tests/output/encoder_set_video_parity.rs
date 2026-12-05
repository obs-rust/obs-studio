//! Tier 3 (#6153): the verbatim C `obs_encoder_set_video()` and
//! `encoder_set_video()` against the Rust exports, on the same real-layout
//! encoder, through the production adapter and the same recording stand-ins
//! for the video output calls and the name lookup. The call logs (each
//! stand-in call with its arguments and the encoder's media and divisor
//! output at that moment, each log line's level and text) and the encoder's
//! fields after the call are compared. No intentional differences.
use core::ffi::c_void;
use obs_c_oracle::parity::cases;
use obs_output::ffi::encoder_set_video::{encoder_set_video, obs_encoder_set_video};
use proptest::prelude::*;
use std::sync::{Mutex, MutexGuard};

type SetFn = unsafe extern "C" fn(*mut c_void, *mut c_void);

/// `struct sv_script` of `oracle/encoder_set_video.c`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct Script {
    bind: u8,
    null: u8,
    kind: i32,
    active: u8,
    initialized: u8,
    old_media: u8,
    next: u8,
    has_override: u8,
    divisor: u32,
}

unsafe extern "C" {
    fn oracle_encoder_set_video_probe(set: SetFn, bind: SetFn, script: *const Script) -> u32;
    fn oracle_encoder_set_video_mutants() -> u32;
    fn oracle_encoder_set_video_mutant_probe(index: u32, script: *const Script) -> u32;
}

/// The probes swap the process-wide log handler around each call, so this
/// module's tests run them one at a time.
static ORACLE: Mutex<()> = Mutex::new(());

fn serial() -> MutexGuard<'static, ()> {
    ORACLE.lock().unwrap_or_else(|e| e.into_inner())
}

fn probe(script: &Script) -> u32 {
    let _serial = serial();
    // SAFETY: the oracle owns the real-layout encoder and the stand-in
    // videos it passes; the stand-ins never touch a real video output.
    unsafe { oracle_encoder_set_video_probe(obs_encoder_set_video, encoder_set_video, script) }
}

/// Both entries; a NULL encoder; audio, video and an unknown type; every
/// active and initialized state; each old and new video; with and without a
/// divisor output; divisors 0, 1, 2 and 7.
fn grid() -> impl Iterator<Item = Script> {
    (0..2u8).flat_map(|bind| {
        (0..2u8).flat_map(move |null| {
            [0i32, 1, 5].into_iter().flat_map(move |kind| {
                (0..4u8).flat_map(move |flags| {
                    (0..3u8).flat_map(move |old_media| {
                        (0..3u8).flat_map(move |next| {
                            (0..2u8).flat_map(move |has_override| {
                                [0u32, 1, 2, 7].into_iter().map(move |divisor| Script {
                                    bind,
                                    null,
                                    kind,
                                    active: flags & 1,
                                    initialized: flags >> 1,
                                    old_media,
                                    next,
                                    has_override,
                                    divisor,
                                })
                            })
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
    let count = unsafe { oracle_encoder_set_video_mutants() };
    assert_eq!(count, 10);
    for index in 0..count {
        assert!(
            grid().any(|script| {
                let _serial = serial();
                // SAFETY: as in `probe`; the index is in range.
                let result = unsafe { oracle_encoder_set_video_mutant_probe(index, &script) };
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
        bind in 0u8..2,
        null in 0u8..2,
        kind in any::<i32>(),
        active in 0u8..2,
        initialized in 0u8..2,
        old_media in 0u8..3,
        next in 0u8..3,
        has_override in 0u8..2,
        divisor in any::<u32>(),
    ) {
        let script = Script {
            bind,
            null,
            kind,
            active,
            initialized,
            old_media,
            next,
            has_override,
            divisor,
        };
        prop_assert_eq!(probe(&script), 0, "{:?}", script);
    }
}
