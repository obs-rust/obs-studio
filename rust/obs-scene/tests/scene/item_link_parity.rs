//! Tier 3: the verbatim C `detach_sceneitem()` and `attach_sceneitem()`
//! against the Rust exports `obs_scene_item_detach_run()` and
//! `obs_scene_item_attach_run()`, on the same real-layout scenes and items
//! and through the production adapter. Every item's prev, next and parent
//! and every scene's first item are compared after each step, over a grid of
//! every well-linked world of four items in two scenes (every order, every
//! split, detached items included) with every single detach and attach and
//! every detach-then-attach move, plus a proptest over worlds in any shape
//! (items after themselves, stale links, items listed in another scene). No
//! intentional differences.
use core::ffi::c_void;
use obs_scene::ffi::item_link::{obs_scene_item_attach_run, obs_scene_item_detach_run};
use proptest::prelude::*;

type DetachFn = unsafe extern "C" fn(*mut c_void);
type AttachFn = unsafe extern "C" fn(*mut c_void, *mut c_void, *mut c_void);

const SCENES: usize = 2;
const ITEMS: usize = 4;
const STEPS: usize = 3;
const NONE: u8 = 0xff;

/// `struct sil_script` of `oracle/scene_item_link.c`.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
struct Script {
    first: [u8; SCENES],
    prev: [u8; ITEMS],
    next: [u8; ITEMS],
    parent: [u8; ITEMS],
    steps: u8,
    op: [u8; STEPS],
    item: [u8; STEPS],
    scene: [u8; STEPS],
    after: [u8; STEPS],
}

unsafe extern "C" {
    fn oracle_scene_item_link_probe(
        detach: DetachFn,
        attach: AttachFn,
        script: *const Script,
    ) -> u32;
    fn oracle_scene_item_link_mutants() -> u32;
    fn oracle_scene_item_link_mutant_probe(index: u32, script: *const Script) -> u32;
}

fn probe(script: &Script) -> u32 {
    // SAFETY: the oracle owns the real-layout scenes and items, live for the
    // call; every link the script sets points into them or is NULL.
    unsafe {
        oracle_scene_item_link_probe(obs_scene_item_detach_run, obs_scene_item_attach_run, script)
    }
}

fn mutant_probe(index: u32, script: &Script) -> u32 {
    // SAFETY: as `probe`, with the oracle's own mutant on both sides.
    unsafe { oracle_scene_item_link_mutant_probe(index, script) }
}

/// A world of well-linked lists: `lists[s]` is scene `s`'s order, bottom
/// first; items in no list are detached with no links.
fn world(lists: [&[u8]; SCENES]) -> Script {
    let mut s = Script {
        first: [NONE; SCENES],
        prev: [NONE; ITEMS],
        next: [NONE; ITEMS],
        parent: [NONE; ITEMS],
        steps: 0,
        op: [0; STEPS],
        item: [0; STEPS],
        scene: [0; STEPS],
        after: [NONE; STEPS],
    };
    for (scene, list) in lists.iter().enumerate() {
        s.first[scene] = list.first().copied().unwrap_or(NONE);
        for (idx, &item) in list.iter().enumerate() {
            let i = usize::from(item);
            s.parent[i] = scene as u8;
            s.prev[i] = if idx == 0 { NONE } else { list[idx - 1] };
            s.next[i] = list.get(idx + 1).copied().unwrap_or(NONE);
        }
    }
    s
}

fn permutations() -> Vec<[u8; ITEMS]> {
    let mut out = Vec::new();
    for a in 0..4u8 {
        for b in 0..4u8 {
            for c in 0..4u8 {
                for d in 0..4u8 {
                    let p = [a, b, c, d];
                    if (0..4).all(|i| p[i + 1..].iter().all(|&x| x != p[i])) {
                        out.push(p);
                    }
                }
            }
        }
    }
    out
}

fn worlds() -> Vec<Script> {
    let mut out = Vec::new();
    for p in permutations() {
        for cut0 in 0..=ITEMS {
            for cut1 in cut0..=ITEMS {
                out.push(world([&p[..cut0], &p[cut0..cut1]]));
            }
        }
    }
    out
}

const AFTERS: [u8; 5] = [NONE, 0, 1, 2, 3];

fn grid() -> Vec<Script> {
    let mut scripts = Vec::new();
    for base in worlds() {
        for item in 0..ITEMS as u8 {
            let mut s = base;
            s.steps = 1;
            s.op[0] = 0;
            s.item[0] = item;
            scripts.push(s);
            for scene in 0..SCENES as u8 {
                for after in AFTERS {
                    let mut s = base;
                    s.steps = 1;
                    s.op[0] = 1;
                    s.item[0] = item;
                    s.scene[0] = scene;
                    s.after[0] = after;
                    scripts.push(s);
                    let mut s = base;
                    s.steps = 2;
                    s.op = [0, 1, 0];
                    s.item = [item, item, 0];
                    s.scene = [0, scene, 0];
                    s.after = [NONE, after, NONE];
                    scripts.push(s);
                }
            }
        }
    }
    scripts
}

#[test]
fn grid_matches_the_original() {
    let scripts = grid();
    assert_eq!(
        scripts.len(),
        24 * 15 * ITEMS * (1 + SCENES * AFTERS.len() * 2)
    );
    for script in &scripts {
        assert_eq!(probe(script), 0, "{script:?}");
    }
}

/// Every planted mutant of the originals differs from them on some script
/// of the grid, so the probe would catch the same change in the port.
#[test]
fn grid_catches_every_mutant() {
    // SAFETY: no arguments.
    let mutants = unsafe { oracle_scene_item_link_mutants() };
    assert!(mutants >= 11);
    let scripts = grid();
    for index in 0..mutants {
        assert!(
            scripts.iter().any(|s| mutant_probe(index, s) != 0),
            "mutant {index} is not caught"
        );
    }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 512, ..ProptestConfig::default() })]
    /// Worlds in any shape: every link any item or NULL, every parent any
    /// scene or NULL.
    #[test]
    fn random_worlds_match_the_original(
        first in proptest::array::uniform2(0u8..5),
        prev in proptest::array::uniform4(0u8..5),
        next in proptest::array::uniform4(0u8..5),
        parent in proptest::array::uniform4(0u8..3),
        steps in 1u8..=3,
        op in proptest::array::uniform3(0u8..2),
        item in proptest::array::uniform3(0u8..4),
        scene in proptest::array::uniform3(0u8..2),
        after in proptest::array::uniform3(0u8..5),
    ) {
        // 4 stands for a NULL item, 2 for a NULL scene.
        let link = |v: u8| if v == 4 { NONE } else { v };
        let script = Script {
            first: first.map(link),
            prev: prev.map(link),
            next: next.map(link),
            parent: parent.map(|p| if p == 2 { NONE } else { p }),
            steps,
            op,
            item,
            scene,
            after: after.map(link),
        };
        prop_assert_eq!(probe(&script), 0, "{:?}", script);
    }
}
