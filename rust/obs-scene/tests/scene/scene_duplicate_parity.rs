//! Tier 3: the verbatim C `obs_scene_duplicate` against the Rust export, on
//! the same real-layout scenes, sources and items and through the production
//! adapter and the same recording stand-ins for the lock, the item
//! references, the canvas, the scene creation, the filter and private
//! settings copies, the source references, copies and releases,
//! `obs_scene_add()` (which can refuse, or let a handler remove the new
//! scene's first item), `duplicate_item_data()`, `resize_scene()` and the
//! NULL scene's log. The call logs (each call with its arguments, the lock
//! depths and a hash of every reference when it starts; then every scene's
//! fields and first item, every item's parent, links, source and
//! references, every source's references, name, id and privacy, and the
//! result) are compared field by field.
//!
//! Intentional difference: a copy to a new item that a handler removed in the
//! add, which the C makes after the item's free and the Rust leaves out
//! (#7853). The oracle does not log such a copy, and checks that the export
//! makes none and releases the reference that comes with each new item. The
//! real use after the free is in test/cmocka/test_scene_item_lifetimes.c.
use core::ffi::{c_char, c_int, c_void};
use obs_scene::ffi::scene_duplicate::obs_scene_duplicate as export;

type DuplicateFn = unsafe extern "C" fn(*mut c_void, *const c_char, c_int) -> *mut c_void;

const OLD_MAX: usize = 5;
/// Script items: 0 to 3 an input, then group A, group B and a group item
/// whose source is no group.
const GROUP_A: u8 = 4;
const GROUP_B: u8 = 5;
const NOT_GROUP: u8 = 6;
/// No item in a group's scene.
const INNER_NONE: u8 = 7;

/// `struct sd_script` of `oracle/scene_duplicate.c`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct Script {
    null_scene: bool,
    old_is_group: bool,
    dup_type: i32,
    count: u32,
    item: [u8; OLD_MAX],
    inner_a: u8,
    inner_b: u8,
    refuse: u32,
    no_copy: u32,
    dying: u32,
    remove_at: u32,
}

unsafe extern "C" {
    fn oracle_scene_duplicate_probe(actual: DuplicateFn, script: *const Script) -> u32;
    fn oracle_scene_duplicate_mutants() -> u32;
    fn oracle_scene_duplicate_mutant_probe(index: u32, script: *const Script) -> u32;
}

fn probe(script: &Script) -> u32 {
    // SAFETY: the oracle owns the real-layout scenes, sources and items it
    // passes; the stand-ins never touch a real scene, source or item.
    unsafe { oracle_scene_duplicate_probe(export, script) }
}

/// The old scenes' items: by hand (empty, distinct inputs, repeats, groups,
/// a group without a scene), then pseudo-random ones.
fn item_lists() -> Vec<Vec<u8>> {
    let mut lists: Vec<Vec<u8>> = vec![
        vec![],
        vec![0],
        vec![0, 1, 2],
        vec![0, 1, 0],
        vec![0, 0, 0],
        vec![1, 0, 1, 0],
        vec![GROUP_A],
        vec![0, GROUP_A, 0],
        vec![GROUP_A, GROUP_B, GROUP_A],
        vec![NOT_GROUP, 1],
        vec![2, GROUP_B, 2, NOT_GROUP, 3],
    ];
    // xorshift32, fixed seed.
    let mut state: u32 = 0x2545_f491;
    let mut next = move || {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        state
    };
    for _ in 0..14 {
        let len = 1 + (next() % 5) as usize;
        lists.push((0..len).map(|_| (next() % 7) as u8).collect());
    }
    lists
}

/// Every list under each type, old scene kind, group contents, refusal,
/// NULL copy, NULL reference and handler removal; then a NULL scene for
/// each type.
fn grid() -> Vec<Script> {
    let mut out = Vec::new();
    for list in item_lists() {
        let mut item = [0u8; OLD_MAX];
        item[..list.len()].copy_from_slice(&list);
        for dup_type in 0..4 {
            for old_is_group in [false, true] {
                for (inner_a, inner_b) in [(0, INNER_NONE), (1, 0)] {
                    for refuse in [0u32, 1 << 0, 1 << 1] {
                        for no_copy in [0u32, 1 << 0] {
                            for dying in [0u32, 1 << 1] {
                                for remove_at in [0u32, 1, 2] {
                                    out.push(Script {
                                        null_scene: false,
                                        old_is_group,
                                        dup_type,
                                        count: u32::try_from(list.len()).unwrap(),
                                        item,
                                        inner_a,
                                        inner_b,
                                        refuse,
                                        no_copy,
                                        dying,
                                        remove_at,
                                    });
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    for dup_type in 0..4 {
        out.push(Script {
            null_scene: true,
            dup_type,
            count: 2,
            item: [0, 1, 0, 0, 0],
            inner_a: INNER_NONE,
            inner_b: INNER_NONE,
            ..Script::default()
        });
    }
    out
}

/// `OBS_PARITY_CASES=reduced` runs every seventh script.
fn cases() -> Vec<Script> {
    let grid = grid();
    if std::env::var("OBS_PARITY_CASES").as_deref() == Ok("reduced") {
        grid.into_iter().step_by(7).collect()
    } else {
        grid
    }
}

#[test]
fn every_call_matches_c() {
    let grid = grid();
    assert_eq!(grid.len(), 14404);
    for script in &cases() {
        assert_eq!(probe(script), 0, "{script:?}");
    }
}

/// Each planted mutant of the original differs from it on some script of
/// the grid.
#[test]
fn planted_mutants_are_caught() {
    // SAFETY: reads a constant.
    let count = unsafe { oracle_scene_duplicate_mutants() };
    assert_eq!(count, 18);
    let grid = grid();
    for index in 0..count {
        assert!(
            grid.iter().any(|script| {
                // SAFETY: as in `probe`; the index is in range.
                let result = unsafe { oracle_scene_duplicate_mutant_probe(index, script) };
                result & 1 != 0
            }),
            "mutant {index} survived"
        );
    }
}
