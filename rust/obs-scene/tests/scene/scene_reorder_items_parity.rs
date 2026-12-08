//! Tier 3: the verbatim C `obs_scene_reorder_items` against the Rust export,
//! on the same real-layout scene and items and through the production
//! adapter and the same recording stand-ins for the scene's lock and
//! reference and `signal_reorder()`. The call logs (each call with its
//! argument, the lock depth and, for the signal, the links of the item it
//! gets; then every item's links, the scene's first item, lock depth and
//! reference balance, and the result) are compared field by field. Every
//! order of length 0 to 4 over the scene's items, a foreign item and NULL,
//! on scenes of 0 to 4 items, at its full size and one off each way, alive
//! and dying; then NULL scenes and orders. No intentional differences.
use core::ffi::c_void;
use obs_scene::ffi::scene_reorder_items::obs_scene_reorder_items as export;

type ReorderFn = unsafe extern "C" fn(*mut c_void, *const *mut c_void, usize) -> bool;

const ORDER_MAX: usize = 7;
const FOREIGN: u8 = 5;
const NONE: u8 = 6;

/// `struct ro_script` of `oracle/scene_reorder_items.c`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct Script {
    null_scene: bool,
    null_order: bool,
    dying: bool,
    count: u32,
    size: u32,
    length: u32,
    item: [u8; ORDER_MAX],
}

unsafe extern "C" {
    fn oracle_scene_reorder_items_probe(actual: ReorderFn, script: *const Script) -> u32;
    fn oracle_scene_reorder_items_mutants() -> u32;
    fn oracle_scene_reorder_items_mutant_probe(index: u32, script: *const Script) -> u32;
}

fn probe(script: &Script) -> u32 {
    // SAFETY: the oracle owns the real-layout scene, items and order it
    // passes, and the size never exceeds the entries it filled (the rest
    // are NULL); the stand-ins never touch a real scene.
    unsafe { oracle_scene_reorder_items_probe(export, script) }
}

fn orders(len: usize, alphabet: &[u8]) -> Vec<Vec<u8>> {
    let mut all = vec![Vec::new()];
    for _ in 0..len {
        all = all
            .into_iter()
            .flat_map(|o| {
                alphabet.iter().map(move |a| {
                    let mut o = o.clone();
                    o.push(*a);
                    o
                })
            })
            .collect();
    }
    all
}

fn grid() -> Vec<Script> {
    let mut out = Vec::new();
    for count in 0..=4u8 {
        let mut alphabet: Vec<u8> = (0..count).collect();
        alphabet.extend([FOREIGN, NONE]);
        for len in 0..=4 {
            for order in orders(len, &alphabet) {
                let mut item = [NONE; ORDER_MAX];
                item[..order.len()].copy_from_slice(&order);
                // One past the order reads a NULL entry, as a caller's
                // longer array would hold.
                for size in [len.saturating_sub(1), len, len + 1] {
                    for dying in [false, true] {
                        out.push(Script {
                            count: u32::from(count),
                            size: u32::try_from(size).unwrap(),
                            length: u32::try_from(ORDER_MAX).unwrap(),
                            item,
                            dying,
                            ..Script::default()
                        });
                    }
                }
            }
        }
    }
    let item = [2, 0, 1, 3, NONE, NONE, NONE];
    for (null_scene, null_order, size) in [
        (true, false, 4),
        (false, true, 4),
        (false, true, 0),
        (true, true, 0),
    ] {
        for count in [0, 4] {
            out.push(Script {
                null_scene,
                null_order,
                count,
                size,
                length: 7,
                item,
                ..Script::default()
            });
        }
    }
    out
}

#[test]
fn every_call_matches_c() {
    let grid = grid();
    for script in &grid {
        assert_eq!(probe(script), 0, "{script:?}");
    }
    assert!(grid.len() > 10_000, "{}", grid.len());
}

/// Each planted mutant of the original differs from it on some call of the
/// grid.
#[test]
fn planted_mutants_are_caught() {
    // SAFETY: reads a constant.
    let count = unsafe { oracle_scene_reorder_items_mutants() };
    assert_eq!(count, 7);
    let grid = grid();
    for index in 0..count {
        assert!(
            grid.iter().any(|script| {
                // SAFETY: as in `probe`; the index is in range.
                let result = unsafe { oracle_scene_reorder_items_mutant_probe(index, script) };
                result & 1 != 0
            }),
            "mutant {index} survived"
        );
    }
}
