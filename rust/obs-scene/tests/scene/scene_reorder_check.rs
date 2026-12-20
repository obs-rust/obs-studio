//! Tier 1 mirrors test_scene_reorder_check.c (and the current-order cases
//! of test_scene_reorder_items2.c) through the safe core. The model is a set
//! of scenes (an item list and a full lock depth) and items (a group's own
//! scene). Every read and lock is logged in order, and each read checks that
//! the scene it reads is locked as the C has it: the top scene by the
//! caller, a group's scene by the walk. The real items and locks stay Tier 2
//! and Tier 3.

use obs_scene::item_order::{Entry, ReorderCheck, reorder_check};
use obs_scene::scene_reorder_check::{CurrentOrder, current_order};
use proptest::prelude::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Call {
    First(usize),
    Next(usize),
    IsGroup(usize),
    GroupScene(usize),
    Lock(usize),
    Unlock(usize),
}
use Call::*;

#[derive(Clone, Debug, Default)]
struct Scene {
    items: Vec<usize>,
    locks: u32,
}

#[derive(Clone, Debug)]
struct Model {
    scenes: Vec<Scene>,
    /// The scene each item is listed in.
    home: Vec<usize>,
    /// The scene a group item owns.
    owns: Vec<Option<usize>>,
    calls: Vec<Call>,
}

impl Model {
    /// `lists[k]` is scene k's items; `groups` maps an item to the scene it
    /// owns. Scene 0 is the caller's and starts locked.
    fn new(lists: &[&[usize]], groups: &[(usize, usize)]) -> Self {
        let count = lists.iter().map(|l| l.len()).sum();
        let mut home = vec![usize::MAX; count];
        for (k, list) in lists.iter().enumerate() {
            for &i in *list {
                home[i] = k;
            }
        }
        let mut owns = vec![None; count];
        for &(item, scene) in groups {
            owns[item] = Some(scene);
        }
        let mut scenes: Vec<Scene> = lists
            .iter()
            .map(|l| Scene {
                items: l.to_vec(),
                locks: 0,
            })
            .collect();
        scenes[0].locks = 1;
        Self {
            scenes,
            home,
            owns,
            calls: Vec::new(),
        }
    }

    fn assert_locked(&self, scene: usize) {
        assert!(self.scenes[scene].locks > 0, "scene {scene} read unlocked");
    }
}

impl CurrentOrder for Model {
    type Scene = usize;
    type Item = usize;

    fn first_item(&mut self, scene: usize) -> Option<usize> {
        self.calls.push(First(scene));
        self.assert_locked(scene);
        self.scenes[scene].items.first().copied()
    }

    fn next(&mut self, item: usize) -> Option<usize> {
        self.calls.push(Next(item));
        let scene = self.home[item];
        self.assert_locked(scene);
        let list = &self.scenes[scene].items;
        let at = list.iter().position(|&i| i == item).unwrap();
        list.get(at + 1).copied()
    }

    fn is_group(&mut self, item: usize) -> bool {
        self.calls.push(IsGroup(item));
        self.assert_locked(self.home[item]);
        self.owns[item].is_some()
    }

    fn group_scene(&mut self, item: usize) -> usize {
        self.calls.push(GroupScene(item));
        self.owns[item].expect("group_scene of a non-group")
    }

    fn full_lock(&mut self, scene: usize) {
        self.calls.push(Lock(scene));
        self.scenes[scene].locks += 1;
    }

    fn full_unlock(&mut self, scene: usize) {
        self.calls.push(Unlock(scene));
        assert!(self.scenes[scene].locks > 0, "scene {scene} unlocked twice");
        self.scenes[scene].locks -= 1;
    }
}

fn top(item: usize) -> Entry<usize> {
    Entry { group: None, item }
}

fn sub(group: usize, item: usize) -> Entry<usize> {
    Entry {
        group: Some(group),
        item,
    }
}

/// An empty scene gives no pairs and reads only its first item.
#[test]
fn empty_scene() {
    let mut m = Model::new(&[&[]], &[]);
    assert_eq!(current_order(&mut m, 0), []);
    assert_eq!(m.calls, [First(0)]);
}

/// Plain items, in list order.
#[test]
fn plain_items_in_list_order() {
    let mut m = Model::new(&[&[2, 0, 1]], &[]);
    assert_eq!(current_order(&mut m, 0), [top(2), top(0), top(1)]);
    assert_eq!(
        m.calls,
        [
            First(0),
            IsGroup(2),
            Next(2),
            IsGroup(0),
            Next(0),
            IsGroup(1),
            Next(1)
        ]
    );
}

/// A group in the middle: its items follow it directly, before the next
/// top-level item, read under its scene's lock, which is released before the
/// group's next is read.
#[test]
fn group_items_follow_the_group() {
    let mut m = Model::new(&[&[0, 1, 2], &[3, 4]], &[(1, 1)]);
    assert_eq!(
        current_order(&mut m, 0),
        [top(0), top(1), sub(1, 3), sub(1, 4), top(2)]
    );
    assert_eq!(
        m.calls,
        [
            First(0),
            IsGroup(0),
            Next(0),
            IsGroup(1),
            GroupScene(1),
            Lock(1),
            First(1),
            Next(3),
            Next(4),
            Unlock(1),
            Next(1),
            IsGroup(2),
            Next(2),
        ]
    );
    assert_eq!(m.scenes[1].locks, 0);
    assert_eq!(m.scenes[0].locks, 1);
}

/// An empty group gives only its own pair; its scene is still locked and
/// unlocked once.
#[test]
fn empty_group() {
    let mut m = Model::new(&[&[0, 1], &[]], &[(0, 1)]);
    assert_eq!(current_order(&mut m, 0), [top(0), top(1)]);
    assert_eq!(
        m.calls,
        [
            First(0),
            IsGroup(0),
            GroupScene(0),
            Lock(1),
            First(1),
            Unlock(1),
            Next(0),
            IsGroup(1),
            Next(1)
        ]
    );
}

/// Only one level: a group's items are not asked whether they are groups,
/// so a group nested in a group gives no pairs for its own items.
#[test]
fn one_level_only() {
    let mut m = Model::new(&[&[0], &[1, 2], &[3]], &[(0, 1), (1, 2)]);
    assert_eq!(current_order(&mut m, 0), [top(0), sub(0, 1), sub(0, 2)]);
    assert!(!m.calls.contains(&IsGroup(1)));
    assert!(!m.calls.contains(&Lock(2)));
}

/// Two groups side by side, each with its own run.
#[test]
fn two_groups() {
    let mut m = Model::new(&[&[0, 1], &[2], &[3, 4]], &[(0, 1), (1, 2)]);
    assert_eq!(
        current_order(&mut m, 0),
        [top(0), sub(0, 2), top(1), sub(1, 3), sub(1, 4)]
    );
    assert_eq!(m.scenes[1].locks, 0);
    assert_eq!(m.scenes[2].locks, 0);
}

/// The check over the walk, as `sceneitems_check2()` runs it: the current
/// order is Same, a rearranged one Apply, a sub-item listed away from its
/// group Apply, anything else Invalid.
#[test]
fn the_check_over_the_current_order() {
    let lists: &[&[usize]] = &[&[0, 1, 2], &[3, 4]];
    let groups = &[(1, 1)];
    let check = |order: &[Entry<usize>]| {
        let mut m = Model::new(lists, groups);
        let current = current_order(&mut m, 0);
        reorder_check(&current, order)
    };
    let same = [top(0), top(1), sub(1, 3), sub(1, 4), top(2)];
    assert_eq!(check(&same), ReorderCheck::Same);
    assert_eq!(
        check(&[top(0), top(1), sub(1, 4), sub(1, 3), top(2)]),
        ReorderCheck::Apply
    );
    assert_eq!(
        check(&[top(0), top(1), top(2), sub(1, 3), sub(1, 4)]),
        ReorderCheck::Apply
    );
    assert_eq!(
        check(&[top(0), top(1), sub(1, 3), top(2)]),
        ReorderCheck::Invalid
    );
    assert_eq!(check(&[]), ReorderCheck::Invalid);
}

/// A model scene tree: scene 0 holds `top` items, `groups` of them own a
/// scene each with `sizes[g]` items.
fn tree(top: usize, group_mask: u8, sizes: [usize; 3]) -> (Vec<Vec<usize>>, Vec<(usize, usize)>) {
    let mut lists = vec![(0..top).collect::<Vec<_>>()];
    let mut groups = Vec::new();
    let mut next = top;
    for (g, &size) in sizes.iter().enumerate().take(top.min(3)) {
        if group_mask >> g & 1 == 0 {
            continue;
        }
        let scene = lists.len();
        lists.push((next..next + size).collect());
        next += size;
        groups.push((g, scene));
    }
    (lists, groups)
}

proptest! {
    /// Every tree: each top item once, in order, each followed by its
    /// group's items in order; every lock released; the top scene still
    /// held as the caller left it.
    #[test]
    fn every_tree(n_top in 0usize..5, mask in 0u8..8, sizes in proptest::array::uniform3(0usize..4)) {
        let (lists, groups) = tree(n_top, mask, sizes);
        let slices: Vec<&[usize]> = lists.iter().map(Vec::as_slice).collect();
        let mut m = Model::new(&slices, &groups);
        let got = current_order(&mut m, 0);
        let mut want = Vec::new();
        for &i in &lists[0] {
            want.push(top(i));
            if let Some(&(_, scene)) = groups.iter().find(|&&(g, _)| g == i) {
                want.extend(lists[scene].iter().map(|&s| sub(i, s)));
            }
        }
        prop_assert_eq!(&got, &want);
        prop_assert_eq!(m.scenes[0].locks, 1);
        for scene in &m.scenes[1..] {
            prop_assert_eq!(scene.locks, 0);
        }
        let check = reorder_check(&got, &want);
        prop_assert_eq!(check, ReorderCheck::Same);
    }
}
