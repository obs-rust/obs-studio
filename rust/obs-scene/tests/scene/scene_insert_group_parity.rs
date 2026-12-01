//! Tier 3: the verbatim C `obs_scene_insert_group` against the Rust export,
//! on the same real-layout scenes, sources and items and through the
//! production adapter and the same recording stand-ins for the scenes'
//! locks, `detach_sceneitem()`, `create_id()`, `obs_scene_add_internal()`,
//! `move_active_child()`, the two group transforms, `resize_group()`, the
//! canvas read and release, `obs_scene_release()` and
//! `signal_handler_signal()`. The call logs (each call with its arguments,
//! the lock depths and the links of the item it gets, in order; then every
//! item's parent and links, each scene's first item and the result) are
//! compared field by field. No intentional differences.
use core::ffi::{c_char, c_void};
use obs_scene::ffi::scene_insert_group::obs_scene_insert_group as export;

type InsertFn =
    unsafe extern "C" fn(*mut c_void, *const c_char, *mut *mut c_void, usize) -> *mut c_void;

/// `struct gi_script` of `oracle/scene_insert_group.c`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct Script {
    null_scene: bool,
    null_items: bool,
    count: u32,
    order: u32,
    foreign: u32,
    groups: u32,
    add_null: bool,
}

unsafe extern "C" {
    fn oracle_scene_insert_group_probe(actual: InsertFn, script: *const Script) -> u32;
    fn oracle_scene_insert_group_mutants() -> u32;
    fn oracle_scene_insert_group_mutant_probe(index: u32, script: *const Script) -> u32;
}

fn probe(script: &Script) -> u32 {
    // SAFETY: the oracle owns the real-layout scenes and items it passes;
    // the stand-ins never touch a real scene or item, and the array is NULL
    // only with a count of 0.
    unsafe { oracle_scene_insert_group_probe(export, script) }
}

/// A NULL scene or not; a NULL array (count 0) or an array of 0 to 3 items
/// in each of their six orders; each item in the scene or the other scene,
/// a group or not; the add answering the group item or NULL.
fn grid() -> impl Iterator<Item = Script> {
    let arrays = (0..4u32)
        .flat_map(|count| (0..6u32).map(move |order| (false, count, order)))
        .chain((0..6u32).map(|order| (true, 0, order)));
    arrays.flat_map(|(null_items, count, order)| {
        [false, true].into_iter().flat_map(move |null_scene| {
            (0..8u32).flat_map(move |foreign| {
                (0..8u32).flat_map(move |groups| {
                    [false, true].into_iter().map(move |add_null| Script {
                        null_scene,
                        null_items,
                        count,
                        order,
                        foreign,
                        groups,
                        add_null,
                    })
                })
            })
        })
    })
}

#[test]
fn every_call_matches_c() {
    let mut cases = 0;
    for script in grid() {
        assert_eq!(probe(&script), 0, "{script:?}");
        cases += 1;
    }
    assert_eq!(cases, 7680);
}

/// Each planted mutant of the original differs from it on some call of the
/// grid.
#[test]
fn planted_mutants_are_caught() {
    // SAFETY: reads a constant.
    let count = unsafe { oracle_scene_insert_group_mutants() };
    assert_eq!(count, 20);
    for index in 0..count {
        assert!(
            grid().any(|script| {
                // SAFETY: as in `probe`; the index is in range.
                let result = unsafe { oracle_scene_insert_group_mutant_probe(index, &script) };
                result & 1 != 0
            }),
            "mutant {index} survived"
        );
    }
}
