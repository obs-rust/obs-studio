//! Tier 3: the verbatim C `canvas_getwidth` and `canvas_getheight` against
//! the Rust exports `obs_scene_canvas_width_run` and
//! `obs_scene_canvas_height_run`, called directly and through the static
//! wrappers of the production adapter, on the same real-layout canvas and weak
//! reference. The answered size, the strong count left and the untouched weak
//! reference are compared. The planted mutants are compared with the original
//! on every stand-in call too (the weak upgrade and the release, which
//! overwrites the canvas's base size, so a read after it shows).
//!
//! Intentional difference (#7763): the C takes a strong reference for the read
//! and can so destroy the canvas on the reading thread. The Rust takes none; it
//! reads inside a gate that the canvas's destroy waits for.
//! `test_canvas_lifetimes` runs it on two threads.
use core::ffi::c_void;

use obs_c_oracle::parity::cases;
use obs_scene::ffi::canvas_size::{obs_scene_canvas_height_run, obs_scene_canvas_width_run};
use proptest::prelude::*;

type SizeFn = unsafe extern "C" fn(*mut c_void) -> u32;

/// `struct csize_script` of `oracle/canvas_size.c`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct Script {
    weak: bool,
    alive: bool,
    cx: u32,
    cy: u32,
}

unsafe extern "C" {
    fn oracle_canvas_size_probe(width: SizeFn, height: SizeFn, script: *const Script) -> u32;
    fn oracle_canvas_size_mutants() -> u32;
    fn oracle_canvas_size_mutant_probe(index: u32, script: *const Script) -> u32;
}

fn probe(script: &Script) -> u32 {
    // SAFETY: the oracle owns the real-layout canvas it passes, on this
    // thread only; the stand-ins never touch a real canvas.
    unsafe {
        oracle_canvas_size_probe(
            obs_scene_canvas_width_run,
            obs_scene_canvas_height_run,
            script,
        )
    }
}

/// Every branch: a NULL reference, a gone canvas and a live one, with sizes
/// that tell the axes apart, a 0 axis and the extremes.
fn grid() -> impl Iterator<Item = Script> {
    [(false, false), (false, true), (true, false), (true, true)]
        .into_iter()
        .flat_map(|(weak, alive)| {
            [(640, 360), (0, 480), (720, 0), (0, 0), (u32::MAX, 1)]
                .into_iter()
                .map(move |(cx, cy)| Script {
                    weak,
                    alive,
                    cx,
                    cy,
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
    let count = unsafe { oracle_canvas_size_mutants() };
    assert_eq!(count, 6);
    for index in 0..count {
        assert!(
            grid().any(|script| {
                // SAFETY: as in `probe`; the index is in range.
                unsafe { oracle_canvas_size_mutant_probe(index, &script) != 0 }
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
    fn random_sizes_match_c(weak: bool, alive: bool, cx: u32, cy: u32) {
        let script = Script { weak, alive, cx, cy };
        prop_assert_eq!(probe(&script), 0, "{:?}", script);
    }
}
