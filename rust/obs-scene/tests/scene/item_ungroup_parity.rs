//! Tier 3: the verbatim C `obs_sceneitem_group_ungroup` and
//! `obs_sceneitem_group_ungroup2` against the Rust exports, on the same
//! real-layout group item, items and scenes and through the production
//! adapter and the same recording stand-ins for the scenes' locks,
//! `signal_item_remove()`, the two group transforms,
//! `obs_scene_add_internal()`, `duplicate_item_data()`,
//! `detach_sceneitem()`, `signal_refresh()` and `obs_sceneitem_release()`.
//! The call logs (each call with its arguments and both scenes' lock depths,
//! in order) are compared field by field.
//!
//! Intentional differences, the calls `differs()` picks out:
//!
//! - An item whose add gives NULL (its source was removed) is left out; the
//!   C copies its data to NULL (#7737).
//! - `obs_sceneitem_group_ungroup()` leaves a group in no scene alone; the C
//!   goes on with a NULL scene (#7738).
//!
//! The reference that comes with each new item (#7740) is counted by the
//! oracle and not compared. The group leaving its scene during the call
//! (#7738), and a new item (#7814), the group or one of its items
//! (#7852) removed by a handler are in
//! test/cmocka/test_scene_item_lifetimes.c. The oracle does not log the
//! references that the export takes on the group and its items, only checks
//! that none is left.
use core::ffi::c_void;
use obs_scene::ffi::item_ungroup::{
    obs_sceneitem_group_ungroup as export, obs_sceneitem_group_ungroup2 as export2,
};

type UngroupFn = unsafe extern "C" fn(*mut c_void);
type Ungroup2Fn = unsafe extern "C" fn(*mut c_void, bool);

/// `struct ug_script` of `oracle/sceneitem_group_ungroup.c`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct Script {
    entry: u32,
    signal: bool,
    null_item: bool,
    is_group: bool,
    has_parent: bool,
    count: u32,
    add_null: u32,
}

unsafe extern "C" {
    fn oracle_sceneitem_group_ungroup_probe(
        actual: UngroupFn,
        actual2: Ungroup2Fn,
        script: *const Script,
    ) -> u32;
    fn oracle_sceneitem_group_ungroup_mutants() -> u32;
    fn oracle_sceneitem_group_ungroup_mutant_probe(index: u32, script: *const Script) -> u32;
}

fn probe(script: &Script) -> u32 {
    // SAFETY: the oracle owns the real-layout items and scenes it passes; the
    // stand-ins never touch a real scene or item.
    unsafe { oracle_sceneitem_group_ungroup_probe(export, export2, script) }
}

/// Every entry (ungroup, ungroup2 with `signal` false or true) on a NULL
/// item or a group item that is a group or not, with a parent or not, with
/// 0 to 3 items, and every set of adds that give NULL.
fn grid() -> impl Iterator<Item = Script> {
    [(0, false), (1, false), (1, true)]
        .into_iter()
        .flat_map(|(entry, signal)| {
            [false, true].into_iter().flat_map(move |null_item| {
                [false, true].into_iter().flat_map(move |is_group| {
                    [false, true].into_iter().flat_map(move |has_parent| {
                        (0..=3u32).flat_map(move |count| {
                            (0..1u32 << count).map(move |add_null| Script {
                                entry,
                                signal,
                                null_item,
                                is_group,
                                has_parent,
                                count,
                                add_null,
                            })
                        })
                    })
                })
            })
        })
}

/// The intentional differences, and nothing else.
fn differs(script: &Script) -> bool {
    let detached = script.entry == 0 && !script.has_parent;
    let refused = script.has_parent && script.add_null != 0;
    !script.null_item && script.is_group && (detached || refused)
}

#[test]
fn every_call_matches_c() {
    let mut cases = 0;
    for script in grid() {
        let expected = u32::from(differs(&script));
        assert_eq!(probe(&script), expected, "{script:?}");
        cases += 1;
    }
    assert_eq!(cases, 360);
}

/// Each planted mutant of the original differs from it on some call of the
/// grid.
#[test]
fn planted_mutants_are_caught() {
    // SAFETY: reads a constant.
    let count = unsafe { oracle_sceneitem_group_ungroup_mutants() };
    assert_eq!(count, 14);
    for index in 0..count {
        assert!(
            grid().filter(|script| !differs(script)).any(|script| {
                // SAFETY: as in `probe`; the index is in range.
                let result = unsafe { oracle_sceneitem_group_ungroup_mutant_probe(index, &script) };
                result & 1 != 0
            }),
            "mutant {index} survived"
        );
    }
}
