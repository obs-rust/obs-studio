//! Tier 3: `obs_view_detach_outputs` (the hidden Rust export) against the
//! original `libobs/obs-view-detach-outputs.c.h` (oracle/view_detach_outputs.c,
//! renamed), on the same fixture core.
//!
//! Each case arms the fixture (mixes, outputs, encoders, videos, a target
//! view), runs one side, and compares: the trace (every lock, unlock, bad
//! lock and bad unlock, in order), the outputs' videos and the encoders'
//! media after the run, whether every lock was released, and whether nothing
//! but those fields changed. The fixed cases cover the shapes the C's walk
//! can meet (no mixes, no outputs, NULL videos, non-matching mixes, several
//! mixes and outputs, duplicate videos, a NULL target, a foreign video, a
//! full list, encoders on the view's videos and on others, and their frame
//! rate divisor's children, #7707); the proptest covers random ones.

use std::sync::MutexGuard;

use obs_c_oracle::view::{
    oracle_view_flush, oracle_view_mix_num, oracle_view_reset, oracle_view_set_trace,
};
use obs_c_oracle::view_detach_outputs::{
    ENCODERS, FOREIGN, MIXES, NONE, OUTPUTS, VdCase, VdResult, oracle_vd_arm, oracle_vd_finish,
    oracle_vd_original,
};
use obs_core::ffi::view as shim;
use proptest::prelude::*;

use super::view_parity::{LOCK, record, take_trace};

/// One world at a time: the fixture and the doubles' trace are per-thread
/// and process-wide respectively, and `obs-tests-core` runs tests in
/// parallel threads.
fn lock() -> MutexGuard<'static, ()> {
    let guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    // SAFETY: the trace hook is a plain function; the doubles call it under
    // LOCK. The reset drops the view doubles' mixes, which this test arms.
    unsafe {
        oracle_view_set_trace(Some(record));
        oracle_view_reset(false, std::ptr::null_mut());
        take_trace();
    }
    guard
}

/// Runs one side on `case`: `rust` picks the shim, else the original.
fn run(case: &VdCase, rust: bool) -> (Vec<String>, VdResult) {
    // SAFETY: under LOCK; the case is within the fixture's limits.
    unsafe {
        oracle_vd_arm(case);
        let mut result = VdResult::default();
        if rust {
            shim::obs_view_detach_outputs(obs_c_oracle::view_detach_outputs::oracle_vd_view(
                case.target,
            ));
            oracle_vd_finish(&mut result);
        } else {
            oracle_vd_original(case, &mut result);
        }
        (take_trace(), result)
    }
}

/// Both sides on `case`: the traces (including each `free_fps_override`)
/// and the results must agree, and the original's run must leave both locks
/// released and nothing else written.
fn compare(case: VdCase) {
    let _guard = lock();
    let (c_trace, c_result) = run(&case, false);
    let (rust_trace, rust_result) = run(&case, true);
    assert_eq!(rust_trace, c_trace, "trace, case {case:?}");
    assert_eq!(rust_result, c_result, "result, case {case:?}");
    assert!(c_result.unlocked, "a lock was left held, case {case:?}");
    assert!(
        c_result.untouched,
        "the run wrote outside an output's video or an encoder's media or fps_override, case {case:?}"
    );
}

/// A case with `mixes` mixes and outputs, filled from the slices.
fn case(mixes: &[(u8, u8)], outputs: &[u8], target: u8) -> VdCase {
    let mut c = VdCase {
        mixes: mixes.len() as u8,
        outputs: outputs.len() as u8,
        target,
        ..VdCase::default()
    };
    for (i, &(video, view)) in mixes.iter().enumerate() {
        c.mix_video[i] = video;
        c.mix_view[i] = view;
    }
    for (i, &video) in outputs.iter().enumerate() {
        c.output_video[i] = video;
    }
    c
}

/// `c` with encoders whose media are the video codes in `encoders`, none
/// with a frame rate divisor's child.
fn with_encoders(mut c: VdCase, encoders: &[u8]) -> VdCase {
    c.encoders = encoders.len() as u8;
    c.encoder_fps = [NONE; ENCODERS];
    for (i, &media) in encoders.iter().enumerate() {
        c.encoder_media[i] = media;
    }
    c
}

/// `c` with the encoders' `fps_override` codes set from `fps`.
fn with_fps(mut c: VdCase, fps: &[u8]) -> VdCase {
    for (i, &code) in fps.iter().enumerate() {
        c.encoder_fps[i] = code;
    }
    c
}

#[test]
fn detach_outputs_parity_fixed() {
    let full: Vec<(u8, u8)> = (0..MIXES).map(|i| ((i % 5) as u8, (i % 3) as u8)).collect();
    let cases = [
        // Nothing listed: the mixes lock alone.
        case(&[], &[], 0),
        // A mix of the view, no outputs.
        case(&[(0, 0)], &[], 0),
        // The view's mix has no video: nothing to detach.
        case(&[(NONE, 0)], &[0], 0),
        // Another view's mix only.
        case(&[(0, 1)], &[0], 0),
        // One match, several outputs, only the matching one cleared.
        case(&[(0, 0)], &[FOREIGN, 0, NONE], 0),
        // Several mixes of the view, and one of another.
        case(&[(1, 0), (2, 1), (3, 0)], &[2, 1, 3, FOREIGN], 0),
        // Duplicate videos: the output still clears once.
        case(&[(0, 0), (0, 0)], &[0], 0),
        // The NULL target matches the mixes with no view (the C has no
        // NULL-view check).
        case(&[(0, 2), (1, 0)], &[0, 1], 2),
        // A foreign video in a mix matches the foreign output video.
        case(&[(FOREIGN, 0)], &[FOREIGN], 0),
        // A full list: all 16 mixes and 4 outputs.
        case(&full, &[0, 1, 2, 3], 0),
        // Outputs whose video no mix holds.
        case(&[(0, 0)], &[FOREIGN, NONE, FOREIGN, NONE], 0),
        // The target view has no mix, but others do.
        case(&[(0, 1), (1, 1)], &[0, 1], 0),
        // #7707: encoders on the view's videos are detached, the others kept.
        with_encoders(case(&[(0, 0), (1, 1)], &[0], 0), &[0, 1, NONE, FOREIGN]),
        // Encoders but no outputs.
        with_encoders(case(&[(2, 0), (3, 0)], &[], 0), &[3, 2]),
        // No mix of the view: the encoders lock is skipped too.
        with_encoders(case(&[(0, 1)], &[], 0), &[0]),
        // #7707: a detached encoder's divisor child is freed; one on another
        // video, and one without a child, are left alone.
        with_fps(
            with_encoders(case(&[(0, 0), (1, 1)], &[], 0), &[0, 1, 0]),
            &[2, 3, NONE],
        ),
        // A child whose code is the view's video itself still goes.
        with_fps(with_encoders(case(&[(0, 0)], &[0], 0), &[0]), &[0]),
    ];
    for c in cases {
        compare(c);
    }
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: obs_c_oracle::parity::cases(256),
        ..ProptestConfig::default()
    })]

    /// Random fixtures: mixes with and without videos, views 0/1/NULL,
    /// outputs, encoders, and a target view (2 and up are NULL).
    #[test]
    fn detach_outputs_parity_random(
        mixes in prop::collection::vec(
            (
                prop_oneof![Just(NONE), Just(FOREIGN), 0u8..4, Just(9u8)],
                prop_oneof![Just(0u8), Just(1u8), Just(2u8), Just(9u8)],
            ),
            0..MIXES,
        ),
        outputs in prop::collection::vec(
            prop_oneof![Just(NONE), Just(FOREIGN), 0u8..4, Just(9u8)],
            0..=OUTPUTS,
        ),
        target in prop_oneof![Just(0u8), Just(1u8), Just(2u8), Just(9u8)],
        encoders in prop::collection::vec(
            prop_oneof![Just(NONE), Just(FOREIGN), 0u8..4, Just(9u8)],
            0..=ENCODERS,
        ),
        fps in prop::collection::vec(
            prop_oneof![Just(NONE), Just(FOREIGN), 0u8..4],
            ENCODERS,
        ),
    ) {
        compare(with_fps(with_encoders(case(&mixes, &outputs, target), &encoders), &fps));
    }
}

/// The mixes the doubles list is what the fixture armed: the shim and the
/// original both read the same list.
#[test]
fn detach_outputs_parity_doubles_mix_list() {
    let _guard = lock();
    let c = case(&[(0, 0), (1, 1), (2, 0)], &[0], 0);
    let _ = run(&c, false);
    // SAFETY: under LOCK; the doubles' list.
    unsafe {
        assert_eq!(oracle_view_mix_num(), 3);
        oracle_view_flush();
    }
}
