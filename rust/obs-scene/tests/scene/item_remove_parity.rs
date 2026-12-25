//! Tier 3: the verbatim C `obs_sceneitem_remove` against the Rust export, on
//! the same real-layout item and scenes and through the production adapter
//! and the same recording stand-ins for `full_lock()`, `full_unlock()`,
//! `obs_sceneitem_remove_internal()` and `obs_sceneitem_release()`. The call
//! logs (each call with its argument and the scenes' lock depth, in order)
//! are compared.
//!
//! Intentional difference (#7738): the Rust checks the item again under the
//! lock, and does nothing when it was removed meanwhile or is in no scene.
//! The original removes and releases it twice. One thread cannot see it but
//! for a parent of NULL, which the C asserts against: the race is in
//! test/cmocka/test_scene_item_lifetimes.c.
use core::ffi::c_void;
use obs_scene::ffi::item_remove::obs_sceneitem_remove as export;

type RemoveFn = unsafe extern "C" fn(*mut c_void);

/// `struct rm_script` of `oracle/sceneitem_remove.c`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct Script {
    removed: bool,
    null_item: bool,
    parent: u32,
}

unsafe extern "C" {
    fn oracle_sceneitem_remove_probe(actual: RemoveFn, script: *const Script) -> u32;
    fn oracle_sceneitem_remove_mutants() -> u32;
    fn oracle_sceneitem_remove_mutant_probe(index: u32, script: *const Script) -> u32;
}

fn probe(script: &Script) -> u32 {
    // SAFETY: the oracle owns the real-layout item and scenes it passes; the
    // stand-ins never touch a real scene or item.
    unsafe { oracle_sceneitem_remove_probe(export, script) }
}

/// Every item: removed or not, NULL or not, in the scene or a group's.
fn grid() -> impl Iterator<Item = Script> {
    [false, true].into_iter().flat_map(|removed| {
        [false, true].into_iter().flat_map(move |null_item| {
            (0..2).map(move |parent| Script {
                removed,
                null_item,
                parent,
            })
        })
    })
}

#[test]
fn every_item_matches_c() {
    for script in grid() {
        assert_eq!(probe(&script), 0, "{script:?}");
    }
}

/// Each planted mutant of the original differs from it on some item of the
/// grid.
#[test]
fn planted_mutants_are_caught() {
    // SAFETY: reads a constant.
    let count = unsafe { oracle_sceneitem_remove_mutants() };
    assert_eq!(count, 8);
    for index in 0..count {
        assert!(
            grid().any(|script| {
                // SAFETY: as in `probe`; the index is in range.
                let result = unsafe { oracle_sceneitem_remove_mutant_probe(index, &script) };
                result & 1 != 0
            }),
            "mutant {index} survived"
        );
    }
}
