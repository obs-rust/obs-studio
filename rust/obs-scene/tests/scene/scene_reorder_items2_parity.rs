//! Tier 3: the verbatim C `obs_scene_reorder_items2` against the Rust
//! export, on the same real-layout scenes, sources and items and through
//! the production adapter and the same recording stand-ins for the scenes'
//! locks and references, `signal_reorder()`, `move_would_recurse()`,
//! `move_active_child()`, the two group transforms, `resize_group()`,
//! `sceneitems_check2()`, `get_sceneitem_parent_group()`,
//! `obs_sceneitem_move_hotkeys()`, `obs_scene_is_group()`, the source names
//! and the warning. The call logs (each call with its arguments, the lock
//! depths and the links of the item it gets, in order; then every item's
//! parent and links, each scene's first item and lock depth, and the result)
//! are compared field by field, except the links an item has when its hotkeys
//! move into a group (#7954, an intentional difference).
use core::ffi::c_void;
use obs_scene::ffi::scene_item_order::OrderInfo;
use obs_scene::ffi::scene_reorder_items2::obs_scene_reorder_items2 as export;

type ReorderFn = unsafe extern "C" fn(*mut c_void, *mut OrderInfo, usize) -> bool;

const ORDER_MAX: usize = 8;
/// An entry's NULL group or item.
const NONE: u8 = 6;
/// The items: 0 and 1 top-level, 2 and 3 groups, 4 in group 2, 5 in group 3.
const GROUP0: u8 = 2;
const GROUP1: u8 = 3;

/// `struct ri_script` of `oracle/scene_reorder_items2.c`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct Script {
    null_scene: bool,
    null_order: bool,
    size: u32,
    length: u32,
    group: [u8; ORDER_MAX],
    item: [u8; ORDER_MAX],
    recurse: u32,
    check: i32,
    dying: bool,
}

unsafe extern "C" {
    fn oracle_scene_reorder_items2_probe(actual: ReorderFn, script: *const Script) -> u32;
    fn oracle_scene_reorder_items2_mutants() -> u32;
    fn oracle_scene_reorder_items2_mutant_probe(index: u32, script: *const Script) -> u32;
}

fn probe(script: &Script) -> u32 {
    // SAFETY: the oracle owns the real-layout scenes, items and order it
    // passes; the stand-ins never touch a real scene or item, and the grid
    // never lets a NULL item reach the relink (the C reads through it).
    unsafe { oracle_scene_reorder_items2_probe(export, script) }
}

/// The orders: by hand (the current order, top-level moves, moves into, out
/// of and between groups, empty runs, a group entry naming a non-group,
/// repeats, NULL groups and items), then pseudo-random ones.
fn orders() -> Vec<Vec<(u8, u8)>> {
    let n = NONE;
    let (g0, g1) = (GROUP0, GROUP1);
    let mut orders: Vec<Vec<(u8, u8)>> = vec![
        vec![(n, 0), (n, 1), (n, g0), (g0, 4), (n, g1), (g1, 5)],
        vec![(n, 1), (n, 0), (n, g0), (g0, 4), (n, g1), (g1, 5)],
        vec![(n, g1), (g1, 5), (n, g0), (g0, 4), (n, 0), (n, 1)],
        vec![(n, g0), (g0, 0), (g0, 4), (g0, 1), (n, g1), (g1, 5)],
        vec![(n, g0), (g0, 4), (g0, 5), (n, g1), (n, 0), (n, 1)],
        vec![(n, 4), (n, 5), (n, 0), (n, 1), (n, g0), (n, g1)],
        vec![(n, g1), (g1, 4), (g1, 0), (n, g0), (g0, 5), (g0, 1)],
        vec![(n, g0), (n, g1), (g1, 4), (g1, 5), (n, 0), (n, 1)],
        vec![(n, 0), (0, 1), (n, g0), (g0, 4), (n, g1), (g1, 5)],
        vec![(n, 0), (n, 0), (n, g0), (g0, 4), (n, g1)],
        vec![(n, g0), (g1, 4), (n, g1), (g0, 5), (n, 0), (n, 1)],
        vec![(n, g0), (g0, g1), (g1, 5), (n, 0)],
        vec![(g0, 0), (n, 1), (n, g0), (g0, 4)],
        vec![(n, 1)],
        vec![(n, g0)],
        vec![(n, g0), (g0, 4)],
        vec![
            (n, n),
            (n, 0),
            (g0, n),
            (n, g0),
            (g0, 4),
            (n, 1),
            (n, g1),
            (g1, 5),
        ],
        vec![
            (g0, 1),
            (g0, n),
            (n, g0),
            (g0, 4),
            (n, 0),
            (n, g1),
            (g1, 5),
            (n, 5),
        ],
    ];
    // xorshift32, fixed seed.
    let mut state: u32 = 0x9e37_79b9;
    let mut next = move || {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        state
    };
    for _ in 0..140 {
        let length = 1 + (next() % 8) as usize;
        let mut pool = [0u8, 1, 2, 3, 4, 5];
        for i in (1..pool.len()).rev() {
            let j = (next() as usize) % (i + 1);
            pool.swap(i, j);
        }
        let order = (0..length)
            .map(|i| {
                let item = if next() % 16 == 0 {
                    NONE
                } else if i < pool.len() {
                    pool[i]
                } else {
                    (next() % 6) as u8
                };
                let group = match next() % 8 {
                    0 | 1 => GROUP0,
                    2 | 3 => GROUP1,
                    4 => (next() % 2) as u8,
                    _ => NONE,
                };
                (group, item)
            })
            .collect();
        orders.push(order);
    }
    orders
}

fn script(order: &[(u8, u8)], size: usize) -> Script {
    let mut s = Script {
        length: u32::try_from(order.len()).unwrap(),
        size: u32::try_from(size).unwrap(),
        group: [NONE; ORDER_MAX],
        item: [NONE; ORDER_MAX],
        ..Script::default()
    };
    for (i, &(group, item)) in order.iter().enumerate() {
        s.group[i] = group;
        s.item[i] = item;
    }
    s
}

/// Every order at its full size and one short, under each recursion
/// answer, order-check answer and reference answer; then a NULL scene, a
/// NULL order and a size of 0. Scripts where the C would read through a
/// NULL item in the relink (the check applies, the scene is not dying and
/// an entry within the size has no item) are left out.
fn grid() -> Vec<Script> {
    let mut out = Vec::new();
    for order in orders() {
        let sizes = [order.len(), order.len().saturating_sub(1)];
        for size in sizes.into_iter().filter(|&size| size > 0) {
            let has_null_item = order[..size].iter().any(|&(_, item)| item == NONE);
            for recurse in [0u32, 0b11_1111, 1 << 4, 1 << 0, 1 << 5] {
                for check in 0..3 {
                    for dying in [false, true] {
                        if has_null_item && check == 1 && !dying {
                            continue;
                        }
                        let mut s = script(&order, size);
                        s.recurse = recurse;
                        s.check = check;
                        s.dying = dying;
                        out.push(s);
                    }
                }
            }
        }
    }
    let order = &orders()[1];
    for (null_scene, null_order, size) in [
        (true, false, order.len()),
        (false, true, order.len()),
        (false, false, 0),
        (true, true, 0),
    ] {
        let mut s = script(order, size);
        s.null_scene = null_scene;
        s.null_order = null_order;
        s.check = 1;
        out.push(s);
    }
    out
}

#[test]
fn every_call_matches_c() {
    let grid = grid();
    for script in &grid {
        assert_eq!(probe(script), 0, "{script:?}");
    }
    assert_eq!(grid.len(), 8434);
}

/// Each planted mutant of the original differs from it on some call of the
/// grid.
#[test]
fn planted_mutants_are_caught() {
    // SAFETY: reads a constant.
    let count = unsafe { oracle_scene_reorder_items2_mutants() };
    assert_eq!(count, 20);
    let grid = grid();
    for index in 0..count {
        assert!(
            grid.iter().any(|script| {
                // SAFETY: as in `probe`; the index is in range.
                let result = unsafe { oracle_scene_reorder_items2_mutant_probe(index, script) };
                result & 1 != 0
            }),
            "mutant {index} survived"
        );
    }
}
