//! Tier 3: the verbatim C `scene_getwidth` and `scene_getheight` against the
//! Rust exports, on the same real-layout scene and source with the same
//! custom-size flag, stored size and weak canvas reference, and the same
//! stand-in main canvas and mix, through the production adapter and the same
//! recording stand-ins for the stored-size loads and the canvas reads. The
//! call logs (each stand-in call with its argument and answer, then the
//! callback's answer) are compared for both callbacks.
//!
//! One intentional difference (#7743): the Rust reads the canvas through a weak
//! reference it takes for the read, not through the source's own. The oracle
//! aborts when a run does not give every one back.
use obs_c_oracle::parity::cases;
use obs_scene::ffi::scene_size::{scene_getheight, scene_getwidth};
use proptest::prelude::*;

type SizeFn = unsafe extern "C" fn(*mut core::ffi::c_void) -> u32;

/// `struct ssz_script` of `oracle/scene_size.c`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct Script {
    custom: bool,
    cx: u32,
    cy: u32,
    canvas: u8,
    canvas_cx: u32,
    canvas_cy: u32,
    mix: bool,
    mix_cx: u32,
    mix_cy: u32,
    main_cx: u32,
    main_cy: u32,
}

unsafe extern "C" {
    fn oracle_scene_size_probe(width: SizeFn, height: SizeFn, script: *const Script) -> u32;
    fn oracle_scene_size_mutants() -> u32;
    fn oracle_scene_size_mutant_probe(index: u32, script: *const Script) -> u32;
}

fn probe(script: &Script) -> u32 {
    // SAFETY: the oracle owns the real-layout scene, source, core, canvas
    // and mix it passes, on this thread only; the stand-ins never touch a
    // real canvas.
    unsafe { oracle_scene_size_probe(scene_getwidth, scene_getheight, script) }
}

/// Each branch: custom size on or off with a stored size of 0x0, distinct
/// values or one axis 0; no canvas or either weak reference, answering a
/// size or 0x0 (gone); a main mix or none; the main canvas's own size apart.
fn grid() -> impl Iterator<Item = Script> {
    [false, true].into_iter().flat_map(|custom| {
        [(0, 0), (5, 7), (9, 0)]
            .into_iter()
            .flat_map(move |(cx, cy)| {
                (0..=2u8).flat_map(move |canvas| {
                    [(0, 0), (11, 13), (0, 15)].into_iter().flat_map(
                        move |(canvas_cx, canvas_cy)| {
                            [false, true].into_iter().map(move |mix| Script {
                                custom,
                                cx,
                                cy,
                                canvas,
                                canvas_cx,
                                canvas_cy,
                                mix,
                                mix_cx: 17,
                                mix_cy: 19,
                                main_cx: 23,
                                main_cy: 29,
                            })
                        },
                    )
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
    let count = unsafe { oracle_scene_size_mutants() };
    assert_eq!(count, 8);
    for index in 0..count {
        assert!(
            grid().any(|script| {
                // SAFETY: as in `probe`; the index is in range.
                unsafe { oracle_scene_size_mutant_probe(index, &script) != 0 }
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
    fn random_sizes_match_c(
        custom in any::<bool>(),
        cx in any::<u32>(),
        cy in any::<u32>(),
        canvas in 0u8..=2,
        canvas_cx in any::<u32>(),
        canvas_cy in any::<u32>(),
        mix in any::<bool>(),
        mix_cx in any::<u32>(),
        mix_cy in any::<u32>(),
        main_cx in any::<u32>(),
        main_cy in any::<u32>(),
    ) {
        let script = Script {
            custom,
            cx,
            cy,
            canvas,
            canvas_cx,
            canvas_cy,
            mix,
            mix_cx,
            mix_cy,
            main_cx,
            main_cy,
        };
        prop_assert_eq!(probe(&script), 0, "{:?}", script);
    }
}
