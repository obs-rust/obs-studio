//! Tier 3: the verbatim C `obs_scene_add` against the Rust export, on the
//! same real-layout scenes and through the production adapter and the same
//! recording stand-ins for `obs_scene_add_internal()` and
//! `signal_handler_signal()`. The call logs (each call with its arguments;
//! the signal with its handler, name and calldata) and the returned items
//! are compared.
//!
//! Intentional difference (#7740): `obs_scene_add_internal()` gives the Rust
//! a reference to the item, which it releases last. The oracle counts it, and
//! does not compare it. The race it closes is in
//! test/cmocka/test_scene_item_lifetimes.c.
use core::ffi::c_void;
use obs_scene::ffi::scene_add::obs_scene_add as export;

type AddFn = unsafe extern "C" fn(*mut c_void, *mut c_void) -> *mut c_void;

/// `struct add_script` of `oracle/scene_add.c`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct Script {
    null_scene: bool,
    null_source: bool,
    answer: u32,
    scene: u32,
}

unsafe extern "C" {
    fn oracle_scene_add_probe(actual: AddFn, script: *const Script) -> u32;
    fn oracle_scene_add_mutants() -> u32;
    fn oracle_scene_add_mutant_probe(index: u32, script: *const Script) -> u32;
}

fn probe(script: &Script) -> u32 {
    // SAFETY: the oracle owns the real-layout scenes, source and items it
    // passes; the stand-ins never touch a real scene or signal handler.
    unsafe { oracle_scene_add_probe(export, script) }
}

/// Every call: NULL scene or not, NULL source or not, the add answering
/// NULL or one of two items, in either scene.
fn grid() -> impl Iterator<Item = Script> {
    [false, true].into_iter().flat_map(|null_scene| {
        [false, true].into_iter().flat_map(move |null_source| {
            (0..3).flat_map(move |answer| {
                (0..2).map(move |scene| Script {
                    null_scene,
                    null_source,
                    answer,
                    scene,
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
    let count = unsafe { oracle_scene_add_mutants() };
    assert_eq!(count, 10);
    for index in 0..count {
        assert!(
            grid().any(|script| {
                // SAFETY: as in `probe`; the index is in range.
                let result = unsafe { oracle_scene_add_mutant_probe(index, &script) };
                result & 1 != 0
            }),
            "mutant {index} survived"
        );
    }
}
