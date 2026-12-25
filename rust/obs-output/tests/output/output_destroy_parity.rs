//! Tier 3 (#6265): the verbatim C `obs_output_destroy()` against the Rust
//! export, on the same real-layout output, through the production adapter,
//! active, waiting to reconnect (#6503), both or neither, with a stop
//! still running elsewhere or not (#6678).
//! Every call that leaves the unit is recorded in order with what it was
//! given: the list removal, the "destroyed" line (level and text), the stop
//! (force flag and timestamp), each sleep of the wait for a running stop
//! (which ends that stop), the wait and join, the plugin's destroy
//! (with where the service points and whether the output is still listed),
//! each encoder's output removal and release, each caption track's destroy
//! and every free with its field; then where the service points.
//!
//! Intentional differences: the wait for a running stop is the Rust thread
//! owner's, so the sleeps are left out of the original's log (#7705); and a
//! destroy while a call that sends signals is inside the output, or on its own
//! reconnect or end thread, is left to the last of them, which puts it on the
//! destruction queue (#7919, `test/cmocka/test_output_thread_owner.c`). An
//! output without a state, as here, has no such users.
use core::ffi::c_void;
use obs_c_oracle::parity::cases;
use obs_output::ffi::output_destroy::obs_output_destroy;
use proptest::prelude::*;

type DestroyFn = unsafe extern "C" fn(*mut c_void);

/// `struct od_script` of `oracle/output_destroy.c`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct Script {
    null: u8,
    valid: u8,
    active: u8,
    service: u8,
    data: u8,
    owns_id: u8,
    error: u8,
    reconnecting: u8,
    video: u16,
    audio: u16,
    tracks: u16,
    stop_running: u8,
    spare: u8,
}

unsafe extern "C" {
    fn oracle_output_destroy_probe(actual: DestroyFn, script: *const Script) -> u32;
    fn oracle_output_destroy_mutants() -> u32;
    fn oracle_output_destroy_mutant_probe(index: u32, script: *const Script) -> u32;
    fn oracle_output_destroy_script_size() -> usize;
}

// The probes swap the process-wide log handler, which a probe in any other
// module of this binary can swap back mid-call, so every test here runs
// alone in its own process (`super::isolated`).
fn probe(script: &Script) -> u32 {
    // SAFETY: the oracle owns the real-layout output it passes; its
    // stand-ins record instead of freeing.
    unsafe { oracle_output_destroy_probe(obs_output_destroy, script) }
}

/// Slot layouts: empty, the first, the last, some, every slot.
const VIDEO_LAYOUTS: [u16; 5] = [0, 0b1, 0b10_0000_0000, 0b10_1010_0101, 0x3ff];
const AUDIO_LAYOUTS: [u16; 5] = [0, 0b1, 0b10_0000, 0b01_0110, 0x3f];
const TRACK_LAYOUTS: [u16; 3] = [0, 0b10_0000_0001, 0b01_0101_1010];

/// Every combination of the nine flags, over the slot layouts.
fn grid() -> impl Iterator<Item = Script> {
    (0..512u16).flat_map(|bits| {
        let flag = move |n: u16| u8::from(bits & (1 << n) != 0);
        VIDEO_LAYOUTS.into_iter().flat_map(move |video| {
            AUDIO_LAYOUTS.into_iter().flat_map(move |audio| {
                TRACK_LAYOUTS.into_iter().map(move |tracks| Script {
                    null: flag(0),
                    valid: flag(1),
                    active: flag(2),
                    service: flag(3),
                    data: flag(4),
                    owns_id: flag(5),
                    error: flag(6),
                    reconnecting: flag(7),
                    stop_running: flag(8),
                    video,
                    audio,
                    tracks,
                    ..Script::default()
                })
            })
        })
    })
}

#[test]
fn script_layout_matches_c() {
    // SAFETY: reads a constant.
    let size = unsafe { oracle_output_destroy_script_size() };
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
    let count = unsafe { oracle_output_destroy_mutants() };
    assert_eq!(count, 25);
    for index in 0..count {
        assert!(
            grid().any(|script| {
                // SAFETY: as in `probe`; the index is in range.
                let result = unsafe { oracle_output_destroy_mutant_probe(index, &script) };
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
        bits in 0u8..=255,
        stop_running in 0u8..=1,
        video in 0u16..0x400,
        audio in 0u16..0x40,
        tracks in 0u16..0x400,
    )| {
        let script = Script {
            null: bits & 1,
            valid: (bits >> 1) & 1,
            active: (bits >> 2) & 1,
            service: (bits >> 3) & 1,
            data: (bits >> 4) & 1,
            owns_id: (bits >> 5) & 1,
            error: (bits >> 6) & 1,
            reconnecting: (bits >> 7) & 1,
            stop_running,
            video, audio, tracks,
            ..Script::default()
        };
        prop_assert_eq!(probe(&script), 0, "{:?}", script);
    });
}
