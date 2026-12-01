//! Tier 3: the verbatim C `obs_scene_add_group`, `obs_scene_add_group2` and
//! `obs_scene_insert_group2` against the Rust exports, through the production
//! adapter and the same recording stand-ins for `obs_scene_insert_group()`
//! and `signal_refresh()`. The call logs (each call with its arguments, in
//! order, then the result) are compared field by field. No intentional
//! differences.
use core::ffi::{c_char, c_void};
use obs_scene::ffi::scene_add_group::{
    obs_scene_add_group, obs_scene_add_group2, obs_scene_insert_group2,
};

type AddGroupFn = unsafe extern "C" fn(*mut c_void, *const c_char) -> *mut c_void;
type AddGroup2Fn = unsafe extern "C" fn(*mut c_void, *const c_char, bool) -> *mut c_void;
type InsertGroup2Fn =
    unsafe extern "C" fn(*mut c_void, *const c_char, *mut *mut c_void, usize, bool) -> *mut c_void;

/// `struct add_group_fns` of `oracle/scene_add_group.c`.
#[repr(C)]
struct Fns {
    add_group: AddGroupFn,
    add_group2: AddGroup2Fn,
    insert_group2: InsertGroup2Fn,
}

/// `struct add_group_script` of `oracle/scene_add_group.c`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct Script {
    entry: u32,
    scene: u32,
    name: u32,
    items: u32,
    count: u32,
    signal: u32,
    result: u32,
}

unsafe extern "C" {
    fn oracle_scene_add_group_probe(actual: *const Fns, script: *const Script) -> u32;
    fn oracle_scene_add_group_mutants() -> u32;
    fn oracle_scene_add_group_mutant_probe(index: u32, script: *const Script) -> u32;
}

const EXPORTS: Fns = Fns {
    add_group: obs_scene_add_group,
    add_group2: obs_scene_add_group2,
    insert_group2: obs_scene_insert_group2,
};

fn probe(script: &Script) -> u32 {
    // SAFETY: the oracle owns the stand-in scenes, names, arrays and items
    // it passes; the stand-ins never dereference them.
    unsafe { oracle_scene_add_group_probe(&EXPORTS, script) }
}

/// Every call: each entry with a NULL or either scene and name, a NULL or
/// either items array with 0 to 3 items (`obs_scene_insert_group2()` only),
/// `signal` false or true (not `obs_scene_add_group()`), and the insert
/// answering NULL or either item.
fn grid() -> impl Iterator<Item = Script> {
    (0..3u32).flat_map(|entry| {
        let (arrays, counts, signals): (&[u32], &[u32], &[u32]) = match entry {
            0 => (&[0], &[0], &[0]),
            1 => (&[0], &[0], &[0, 1]),
            _ => (&[0, 5, 6], &[0, 1, 2, 3], &[0, 1]),
        };
        [0, 1, 2].into_iter().flat_map(move |scene| {
            [0, 3, 4].into_iter().flat_map(move |name| {
                arrays.iter().flat_map(move |&items| {
                    counts.iter().flat_map(move |&count| {
                        signals.iter().flat_map(move |&signal| {
                            [0, 7, 8].into_iter().map(move |result| Script {
                                entry,
                                scene,
                                name,
                                items,
                                count,
                                signal,
                                result,
                            })
                        })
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
    let count = unsafe { oracle_scene_add_group_mutants() };
    assert_eq!(count, 12);
    for index in 0..count {
        assert!(
            grid().any(|script| {
                // SAFETY: as in `probe`; the index is in range.
                let result = unsafe { oracle_scene_add_group_mutant_probe(index, &script) };
                result & 1 != 0
            }),
            "mutant {index} survived"
        );
    }
}
