//! Tier 3: the verbatim C `obs_scene_insert_group` against the Rust export,
//! on the same real-layout scenes, sources and items and through the
//! production adapter and the same recording stand-ins for the scenes'
//! locks, `detach_sceneitem()`, `create_id()`, `obs_scene_add_internal()`,
//! `move_active_child()`, the two group transforms, `resize_group()`, the
//! canvas read and release, `obs_scene_release()` and
//! `signal_handler_signal()`. The call logs (each call with its arguments,
//! the lock depths and the links of the item it gets, in order; then every
//! item's parent and links, each scene's first item and the result) are
//! compared field by field.
//!
//! Intentional differences: with items, a group item that could not be added
//! answers NULL, the calls `differs()` picks out; the C reads through it. The
//! reference that comes with the group item (#7740) is counted by the oracle
//! and not compared. An item that leaves the scene, or joins the group, during
//! the call (#7739) is in test/cmocka/test_scene_item_lifetimes.c. The calls
//! for the items are compared by kind, each kind in its order and without the
//! links they saw: the group's list is complete before any of them runs, or
//! still empty (#7925). `remove_group_transform()` of the original is matched
//! with the export's transform update of the same item. The export's look at
//! the group after the signal, one lock and unlock of the scene, is dropped.
//! What a handler does during the call, and an array that has an item twice,
//! are in test/cmocka/test_scene_insert_group.c.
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

/// The array's items by position: permutation `order`, as in the oracle.
const ORDERS: [[u32; 3]; 6] = [
    [0, 1, 2],
    [0, 2, 1],
    [1, 0, 2],
    [1, 2, 0],
    [2, 0, 1],
    [2, 1, 0],
];

/// The intentional differences, and nothing else: items that pass the checks,
/// and an add that gives NULL.
fn differs(script: &Script) -> bool {
    let refused = script.foreign | script.groups;
    let mut items = ORDERS[script.order as usize]
        .iter()
        .take(script.count as usize);
    script.add_null
        && !script.null_scene
        && script.count > 0
        && items.all(|i| refused >> i & 1 == 0)
}

#[test]
fn every_call_matches_c() {
    let mut cases = 0;
    for script in grid() {
        let expected = u32::from(differs(&script));
        assert_eq!(probe(&script), expected, "{script:?}");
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
            grid().filter(|script| !differs(script)).any(|script| {
                // SAFETY: as in `probe`; the index is in range.
                let result = unsafe { oracle_scene_insert_group_mutant_probe(index, &script) };
                result & 1 != 0
            }),
            "mutant {index} survived"
        );
    }
}
