//! Tier 1 mirrors test_scene_remove_all_items.c through the safe core. The
//! model is one scene (an item list and its full lock) and its items. Every
//! read and call is logged in order, each read and the unlink check that the
//! full lock is held, each release checks that it is not, and the unlink
//! drops the item from the list and clears its next, as
//! `detach_sceneitem()` does. The real items, locks and releases stay Tier 2
//! and Tier 3.

use obs_scene::remove_all_items::{RemoveAllItems, remove_all_items};
use proptest::prelude::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Call {
    Lock(usize),
    Unlock(usize),
    First(usize),
    Next(usize),
    Remove(usize),
    Release(usize),
}
use Call::*;

#[derive(Default)]
struct Model {
    scene: usize,
    items: Vec<usize>,
    unlinked: Vec<usize>,
    released: Vec<usize>,
    locked: bool,
    log: Vec<Call>,
}

impl Model {
    /// Scene `scene` with items `0..count` in list order.
    fn new(scene: usize, count: usize) -> Self {
        Self {
            scene,
            items: (0..count).collect(),
            ..Self::default()
        }
    }

    fn assert_scene(&self, scene: usize) {
        assert_eq!(scene, self.scene, "only the scene being emptied is touched");
    }

    fn assert_locked(&self, what: &str) {
        assert!(self.locked, "{what} must run under the scene's full lock");
    }
}

impl RemoveAllItems for Model {
    type Scene = usize;
    type Item = usize;

    fn full_lock(&mut self, scene: usize) {
        self.assert_scene(scene);
        assert!(!self.locked, "the full lock is taken once");
        self.locked = true;
        self.log.push(Lock(scene));
    }

    fn full_unlock(&mut self, scene: usize) {
        self.assert_scene(scene);
        assert!(
            self.locked,
            "the full lock is released once, after it was taken"
        );
        self.locked = false;
        self.log.push(Unlock(scene));
    }

    fn first_item(&mut self, scene: usize) -> Option<usize> {
        self.assert_scene(scene);
        self.assert_locked("reading the first item");
        self.log.push(First(scene));
        self.items.first().copied()
    }

    fn next(&mut self, item: usize) -> Option<usize> {
        self.assert_locked("reading an item's next");
        assert!(
            !self.unlinked.contains(&item),
            "next read from an unlinked item"
        );
        self.log.push(Next(item));
        let at = self
            .items
            .iter()
            .position(|&i| i == item)
            .expect("item in the list");
        self.items.get(at + 1).copied()
    }

    fn remove_internal(&mut self, item: usize) {
        self.assert_locked("the unlink");
        assert!(!self.unlinked.contains(&item), "an item is unlinked once");
        self.log.push(Remove(item));
        self.items.retain(|&i| i != item);
        self.unlinked.push(item);
    }

    fn release(&mut self, item: usize) {
        assert!(!self.locked, "an item is released after the unlock");
        assert!(
            self.unlinked.contains(&item),
            "only unlinked items are released"
        );
        assert!(!self.released.contains(&item), "an item is released once");
        self.log.push(Release(item));
        self.released.push(item);
    }
}

/// The C call sequence for a scene with items `0..count`.
fn expected(scene: usize, count: usize) -> Vec<Call> {
    let mut log = vec![Lock(scene), First(scene)];
    for i in 0..count {
        log.push(Next(i));
        log.push(Remove(i));
    }
    log.push(Unlock(scene));
    log.extend((0..count).map(Release));
    log
}

fn run(scene: usize, count: usize) -> Model {
    let mut model = Model::new(scene, count);
    remove_all_items(&mut model, scene);
    model
}

// destroy_removes_then_releases: every item leaves in list order under the
// lock, then each is released outside it.
#[test]
fn removes_in_list_order_then_releases_after_unlock() {
    let model = run(4, 3);
    assert_eq!(model.log, expected(4, 3));
    assert!(model.items.is_empty());
    assert_eq!(model.released, vec![0, 1, 2]);
    assert!(!model.locked);
}

// Each item's next is read before its unlink clears it.
#[test]
fn reads_next_before_the_unlink() {
    let model = run(0, 2);
    let next0 = model.log.iter().position(|c| *c == Next(0)).unwrap();
    let remove0 = model.log.iter().position(|c| *c == Remove(0)).unwrap();
    assert!(next0 < remove0);
}

// No release before the unlock: the sources they free are released outside
// the scene's locks (all sources still found at each item_remove).
#[test]
fn no_release_before_the_unlock() {
    let model = run(0, 5);
    let unlock = model.log.iter().position(|c| *c == Unlock(0)).unwrap();
    assert!(model.log[..unlock].iter().all(|c| !matches!(c, Release(_))));
    assert_eq!(model.log[unlock + 1..].len(), 5);
}

// destroy_releases_group_with_items: a group item is one item of the walk;
// the group's own scene is emptied by its own walk later.
#[test]
fn a_group_item_is_released_like_any_item() {
    let top = run(1, 2);
    assert_eq!(top.log, expected(1, 2));
    let group = run(2, 2);
    assert_eq!(group.log, expected(2, 2));
}

// load_empties_scene_first: the same walk; the list is empty after it.
#[test]
fn leaves_the_scene_empty() {
    let model = run(3, 2);
    assert!(model.items.is_empty());
    assert_eq!(model.unlinked, vec![0, 1]);
}

// destroy_empty_scene: lock, read the (NULL) first item, unlock, nothing
// else.
#[test]
fn empty_scene_only_locks() {
    let model = run(0, 0);
    assert_eq!(model.log, vec![Lock(0), First(0), Unlock(0)]);
}

// A single item: its next (NULL) is still read.
#[test]
fn single_item_reads_its_null_next() {
    let model = run(0, 1);
    assert_eq!(
        model.log,
        vec![Lock(0), First(0), Next(0), Remove(0), Unlock(0), Release(0)]
    );
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(128))]

    #[test]
    fn any_list_follows_the_c_sequence(scene in 0usize..4, count in 0usize..48) {
        let model = run(scene, count);
        prop_assert_eq!(model.log, expected(scene, count));
        prop_assert!(model.items.is_empty());
        prop_assert_eq!(model.released, (0..count).collect::<Vec<_>>());
    }
}
