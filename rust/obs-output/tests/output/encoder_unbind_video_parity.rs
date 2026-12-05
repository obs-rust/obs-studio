//! Tier 3 (#6166): the verbatim C `obs_encoder_unbind_video()` and
//! `obs_encoder_rebind_video()` against the Rust exports, on the same
//! real-layout encoder, through the production adapter and the same
//! recording stand-ins for the init lock, `obs_encoder_shutdown()` and
//! `encoder_set_video()`. The call logs (each stand-in call with its
//! arguments and the encoder's media, original video and initialized flag at
//! that moment), the result and the encoder's fields after the call are
//! compared. No intentional differences.
use core::ffi::c_void;
use obs_c_oracle::parity::cases;
use obs_output::ffi::encoder_unbind_video::{obs_encoder_rebind_video, obs_encoder_unbind_video};
use proptest::prelude::*;
use std::sync::{Mutex, MutexGuard};

type UnbindFn = unsafe extern "C" fn(*mut c_void, *const *mut c_void, usize) -> *mut c_void;
type RebindFn = unsafe extern "C" fn(*mut c_void, *mut c_void);

/// `struct uv_script` of `oracle/encoder_unbind_video.c`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct Script {
    rebind: u8,
    kind: i32,
    active: u8,
    initialized: u8,
    media: u8,
    original: u8,
    list: u8,
    next: u8,
    restores: u8,
}

unsafe extern "C" {
    fn oracle_encoder_unbind_video_probe(
        unbind: UnbindFn,
        rebind: RebindFn,
        script: *const Script,
    ) -> u32;
    fn oracle_encoder_unbind_video_mutants() -> u32;
    fn oracle_encoder_unbind_video_mutant_probe(index: u32, script: *const Script) -> u32;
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
    // videos it passes; the stand-ins never touch a real lock, encoder
    // instance or video output.
    unsafe {
        oracle_encoder_unbind_video_probe(
            obs_encoder_unbind_video,
            obs_encoder_rebind_video,
            script,
        )
    }
}

/// Both entries; audio, video and an unknown type; every active and
/// initialized state; no media, a freed one, one outside the list; the
/// original video unset, the same or another; each list shape; each rebind
/// video; a shutdown that does or does not put a video back.
fn grid() -> impl Iterator<Item = Script> {
    (0..2u8).flat_map(|rebind| {
        [0i32, 1, 5].into_iter().flat_map(move |kind| {
            (0..4u8).flat_map(move |flags| {
                [0u8, 1, 2, 3].into_iter().flat_map(move |media| {
                    [0u8, 1, 4].into_iter().flat_map(move |original| {
                        (0..7u8).flat_map(move |list| {
                            [0u8, 2].into_iter().flat_map(move |next| {
                                [0u8, 4].into_iter().map(move |restores| Script {
                                    rebind,
                                    kind,
                                    active: flags & 1,
                                    initialized: flags >> 1,
                                    media,
                                    original,
                                    list,
                                    next,
                                    restores,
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
    let count = unsafe { oracle_encoder_unbind_video_mutants() };
    assert_eq!(count, 11);
    for index in 0..count {
        assert!(
            grid().any(|script| {
                let _serial = serial();
                // SAFETY: as in `probe`; the index is in range.
                let result = unsafe { oracle_encoder_unbind_video_mutant_probe(index, &script) };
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
        rebind in 0u8..2,
        kind in any::<i32>(),
        active in 0u8..2,
        initialized in 0u8..2,
        media in 0u8..5,
        original in 0u8..5,
        list in 0u8..7,
        next in 0u8..5,
        restores in 0u8..5,
    ) {
        let script = Script {
            rebind,
            kind,
            active,
            initialized,
            media,
            original,
            list,
            next,
            restores,
        };
        prop_assert_eq!(probe(&script), 0, "{:?}", script);
    }
}
