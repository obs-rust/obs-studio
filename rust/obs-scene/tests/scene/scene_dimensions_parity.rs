//! Tier 3: the verbatim C `get_scene_dimensions` against the Rust export
//! `obs_scene_dimensions_run`, on the same real-layout item, parent scene and
//! scene source with the same parent, group flag and weak canvas reference,
//! and the same stand-in core, main canvas and mix, through the production
//! adapter and the same recording stand-ins for the canvas and scene size
//! reads (the canvas width read can move the scene's source to another
//! reference). The call logs (each stand-in call with its argument and
//! answer, then both outputs as bit patterns) are compared.
//!
//! One intentional difference (#7743): the Rust reads the canvas through a weak
//! reference it takes for the read, not through the source's own. The oracle
//! aborts when a run does not give every one back.
use obs_c_oracle::parity::cases;
use obs_scene::ffi::scene_dimensions::obs_scene_dimensions_run;
use proptest::prelude::*;

type DimensionsFn = unsafe extern "C" fn(*const core::ffi::c_void, *mut f32, *mut f32);

/// `struct sdim_script` of `oracle/scene_dimensions.c`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct Script {
    parent: bool,
    group: bool,
    canvas: u8,
    after_width: u8,
    canvas_cx: [u32; 2],
    canvas_cy: [u32; 2],
    scene_cx: u32,
    scene_cy: u32,
    main_canvas: bool,
    mix: bool,
    mix_cx: u32,
    mix_cy: u32,
    main_cx: u32,
    main_cy: u32,
}

unsafe extern "C" {
    fn oracle_scene_dimensions_probe(run: DimensionsFn, script: *const Script) -> u32;
    fn oracle_scene_dimensions_mutants() -> u32;
    fn oracle_scene_dimensions_mutant_probe(index: u32, script: *const Script) -> u32;
}

fn probe(script: &Script) -> u32 {
    // SAFETY: the oracle owns the real-layout item, scene, source, core,
    // canvas and mix it passes, on this thread only; the stand-ins never
    // touch a real canvas or scene.
    unsafe { oracle_scene_dimensions_probe(obs_scene_dimensions_run, script) }
}

/// Every branch: no parent, a scene or a group; no canvas or either weak
/// reference, moved to none, the same or the other one by the width read,
/// each answering a size or 0 (gone); no main canvas, one with no mix or a
/// mix; the main canvas's own size and the scene's size apart.
fn grid() -> impl Iterator<Item = Script> {
    [(false, false), (true, false), (true, true)]
        .into_iter()
        .flat_map(|(parent, group)| {
            (0..=2u8).flat_map(move |canvas| {
                (0..=2u8).flat_map(move |after_width| {
                    [([11, 0], [13, 0]), ([0, 31], [0, 37]), ([11, 31], [13, 37])]
                        .into_iter()
                        .flat_map(move |(canvas_cx, canvas_cy)| {
                            [(false, false), (true, false), (true, true)]
                                .into_iter()
                                .map(move |(main_canvas, mix)| Script {
                                    parent,
                                    group,
                                    canvas,
                                    after_width,
                                    canvas_cx,
                                    canvas_cy,
                                    scene_cx: 5,
                                    scene_cy: 7,
                                    main_canvas,
                                    mix,
                                    mix_cx: 17,
                                    mix_cy: 19,
                                    main_cx: 23,
                                    main_cy: 29,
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
    let count = unsafe { oracle_scene_dimensions_mutants() };
    assert_eq!(count, 10);
    for index in 0..count {
        assert!(
            grid().any(|script| {
                // SAFETY: as in `probe`; the index is in range.
                unsafe { oracle_scene_dimensions_mutant_probe(index, &script) != 0 }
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
    fn random_dimensions_match_c(
        parent in any::<bool>(),
        group in any::<bool>(),
        canvas in 0u8..=2,
        after_width in 0u8..=2,
        canvas_cx in any::<[u32; 2]>(),
        canvas_cy in any::<[u32; 2]>(),
        scene_cx in any::<u32>(),
        scene_cy in any::<u32>(),
        main_canvas in any::<bool>(),
        mix in any::<bool>(),
        mix_cx in any::<u32>(),
        mix_cy in any::<u32>(),
        main_cx in any::<u32>(),
        main_cy in any::<u32>(),
    ) {
        let script = Script {
            parent,
            group,
            canvas,
            after_width,
            canvas_cx,
            canvas_cy,
            scene_cx,
            scene_cy,
            main_canvas,
            mix,
            mix_cx,
            mix_cy,
            main_cx,
            main_cy,
        };
        prop_assert_eq!(probe(&script), 0, "{:?}", script);
    }
}
