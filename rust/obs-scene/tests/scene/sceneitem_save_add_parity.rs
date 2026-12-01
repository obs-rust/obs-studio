//! Tier 3: the verbatim C `obs_sceneitem_save`, `sceneitem_restore` and
//! `obs_sceneitems_add` against the Rust exports, through the production
//! adapter and the same recording stand-ins for `scene_save_item()`,
//! `scene_load_item()` and `obs_data_array_enum()`. The call logs (each call
//! with its arguments, in order) are compared. No intentional differences.
use core::ffi::c_void;
use obs_scene::ffi::sceneitem_save_add::{
    obs_sceneitem_save, obs_sceneitems_add, sceneitem_restore,
};

type PairFn = unsafe extern "C" fn(*mut c_void, *mut c_void);

/// `struct save_add_fns` of `oracle/sceneitem_save_add.c`.
#[repr(C)]
struct Fns {
    save: PairFn,
    restore: PairFn,
    add: PairFn,
}

/// `struct save_add_script` of `oracle/sceneitem_save_add.c`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct Script {
    entry: u32,
    first: u32,
    second: u32,
    count: u32,
}

unsafe extern "C" {
    fn oracle_sceneitem_save_add_probe(actual: *const Fns, script: *const Script) -> u32;
    fn oracle_sceneitem_save_add_mutants() -> u32;
    fn oracle_sceneitem_save_add_mutant_probe(index: u32, script: *const Script) -> u32;
}

const EXPORTS: Fns = Fns {
    save: obs_sceneitem_save,
    restore: sceneitem_restore,
    add: obs_sceneitems_add,
};

fn probe(script: &Script) -> u32 {
    // SAFETY: the oracle owns the stand-in scenes, items, arrays and
    // elements it passes; the stand-ins never dereference them.
    unsafe { oracle_sceneitem_save_add_probe(&EXPORTS, script) }
}

/// Every call: each entry with each argument NULL, either scene, item or
/// array, or an element, and arrays of 0 to 3 elements.
fn grid() -> impl Iterator<Item = Script> {
    (0..3).flat_map(|entry| {
        let (firsts, seconds): (&[u32], &[u32]) = match entry {
            // obs_sceneitem_save(item, arr)
            0 => (&[0, 3, 4], &[0, 5, 6]),
            // sceneitem_restore(data, vp)
            1 => (&[0, 7, 8, 9], &[0, 1, 2]),
            // obs_sceneitems_add(scene, data)
            _ => (&[0, 1, 2], &[0, 5, 6]),
        };
        firsts.iter().flat_map(move |&first| {
            seconds.iter().flat_map(move |&second| {
                (0..4).map(move |count| Script {
                    entry,
                    first,
                    second,
                    count,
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
    let count = unsafe { oracle_sceneitem_save_add_mutants() };
    assert_eq!(count, 10);
    for index in 0..count {
        assert!(
            grid().any(|script| {
                // SAFETY: as in `probe`; the index is in range.
                let result = unsafe { oracle_sceneitem_save_add_mutant_probe(index, &script) };
                result & 1 != 0
            }),
            "mutant {index} survived"
        );
    }
}
