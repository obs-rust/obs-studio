//! Tier 3: the verbatim C `obs_sceneitem_group_add_item` and
//! `obs_sceneitem_group_remove_item` against the Rust exports, on the same
//! real-layout group item, item and scenes and through the production
//! adapter and the same recording stand-ins for the scenes' locks,
//! `move_would_recurse()`, the two group transforms, the detach and attach,
//! `move_active_child()`, `resize_group()`, `signal_refresh()`, `blog()` and
//! `obs_source_get_name()`. The call logs (each call with its arguments and
//! the scenes' lock depths, in order, then where the item ended up) are
//! compared field by field.
//!
//! Intentional differences (#7738): a group in no scene is left alone, the
//! calls `differs()` picks out; the C goes on with a NULL scene. An item or a
//! group that leaves its scene before the locks are held is left alone too;
//! that race is in test/cmocka/test_scene_item_lifetimes.c.
use core::ffi::c_void;
use obs_scene::ffi::item_group_add_remove::{
    obs_sceneitem_group_add_item as add_export, obs_sceneitem_group_remove_item as remove_export,
};

type MoveFn = unsafe extern "C" fn(*mut c_void, *mut c_void);

/// `struct gm_script` of `oracle/sceneitem_group_add_remove.c`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct Script {
    entry: u32,
    null_group: bool,
    null_item: bool,
    is_group: bool,
    group_parent: u32,
    item_parent: u32,
    recurse: bool,
}

unsafe extern "C" {
    fn oracle_sceneitem_group_add_remove_probe(
        actual_add: MoveFn,
        actual_remove: MoveFn,
        script: *const Script,
    ) -> u32;
    fn oracle_sceneitem_group_add_remove_mutants() -> u32;
    fn oracle_sceneitem_group_add_remove_mutant_probe(index: u32, script: *const Script) -> u32;
}

fn probe(script: &Script) -> u32 {
    // SAFETY: the oracle owns the real-layout items and scenes it passes; the
    // stand-ins never touch a real scene or item.
    unsafe { oracle_sceneitem_group_add_remove_probe(add_export, remove_export, script) }
}

/// Both entries on a NULL group or item, a group item that is a group or
/// not, the group's and the item's parent each NULL, the scene, the group's
/// scene or another scene, and the recursion check either way.
fn grid() -> impl Iterator<Item = Script> {
    (0..2u32).flat_map(|entry| {
        [false, true].into_iter().flat_map(move |null_group| {
            [false, true].into_iter().flat_map(move |null_item| {
                [false, true].into_iter().flat_map(move |is_group| {
                    (0..4u32).flat_map(move |group_parent| {
                        (0..4u32).flat_map(move |item_parent| {
                            [false, true].into_iter().map(move |recurse| Script {
                                entry,
                                null_group,
                                null_item,
                                is_group,
                                group_parent,
                                item_parent,
                                recurse,
                            })
                        })
                    })
                })
            })
        })
    })
}

/// The intentional differences, and nothing else: a group in no scene, with an
/// item that the parent checks let through.
fn differs(script: &Script) -> bool {
    let allowed = if script.entry == 0 {
        script.item_parent == 0
    } else {
        script.item_parent == 2
    };
    !script.null_group
        && !script.null_item
        && script.is_group
        && script.group_parent == 0
        && allowed
}

#[test]
fn every_call_matches_c() {
    let mut cases = 0;
    for script in grid() {
        let expected = u32::from(differs(&script));
        assert_eq!(probe(&script), expected, "{script:?}");
        cases += 1;
    }
    assert_eq!(cases, 512);
}

/// Each planted mutant of the original differs from it on some call of the
/// grid.
#[test]
fn planted_mutants_are_caught() {
    // SAFETY: reads a constant.
    let count = unsafe { oracle_sceneitem_group_add_remove_mutants() };
    assert_eq!(count, 17);
    for index in 0..count {
        assert!(
            grid().filter(|script| !differs(script)).any(|script| {
                // SAFETY: as in `probe`; the index is in range.
                let result =
                    unsafe { oracle_sceneitem_group_add_remove_mutant_probe(index, &script) };
                result & 1 != 0
            }),
            "mutant {index} survived"
        );
    }
}
