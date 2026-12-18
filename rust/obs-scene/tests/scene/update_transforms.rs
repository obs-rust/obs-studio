//! Tier 1 mirrors test_scene_update_transforms.c (and the walk cases of
//! test_scene_transform_update_walk.c and test_scene_prune_sources.c)
//! through the safe core. The model is a set of scenes (an item list and a
//! video lock) and items (a removed source, a group's own scene, a pending
//! transform update, the group resize flag). Every read and call is logged
//! in order, each read and call checks that the locks the C holds there are
//! held, and the unlink drops an item from its list and clears its next, as
//! `detach_sceneitem()` does. The real items, locks and transforms stay
//! Tier 2 and Tier 3.

use obs_scene::update_transforms::{UpdateTransforms, update_transforms};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Call {
    First(usize),
    Next(usize),
    Flag(usize),
    Removed(usize),
    Remove(usize),
    Push(usize),
    IsGroup(usize),
    GroupScene(usize),
    Lock(usize),
    Unlock(usize),
    Needs(usize, bool),
    Update(usize),
    Resize(usize, bool),
}
use Call::*;

#[derive(Clone, Debug, Default)]
struct Scene {
    items: Vec<usize>,
    locked: bool,
}

#[derive(Clone, Debug, Default)]
struct Item {
    scene: usize,
    removed: bool,
    group: Option<usize>,
    pending: bool,
    resize_flag: bool,
    unlinked: bool,
}

#[derive(Default)]
struct Model {
    scenes: Vec<Scene>,
    items: Vec<Item>,
    removed: Vec<usize>,
    log: Vec<Call>,
}

impl Model {
    fn scene(&mut self) -> usize {
        self.scenes.push(Scene::default());
        self.scenes.len() - 1
    }

    fn item(&mut self, scene: usize) -> usize {
        self.items.push(Item {
            scene,
            ..Item::default()
        });
        let item = self.items.len() - 1;
        self.scenes[scene].items.push(item);
        item
    }

    /// A group item in `scene` and its own (empty) scene.
    fn group(&mut self, scene: usize) -> (usize, usize) {
        let own = self.scene();
        let item = self.item(scene);
        self.items[item].group = Some(own);
        (item, own)
    }

    fn assert_locked(&self, scene: usize, what: &str) {
        assert!(
            self.scenes[scene].locked,
            "{what} without scene {scene}'s lock"
        );
    }

    fn assert_item_locked(&self, item: usize, what: &str) {
        self.assert_locked(self.items[item].scene, what);
    }

    /// Walk `top` as `scene_video_render()` does: under its lock, with no
    /// group.
    fn walk(&mut self, top: usize, size_changed: bool) {
        self.scenes[top].locked = true;
        update_transforms(self, top, None, size_changed);
        assert!(
            self.scenes[top].locked,
            "the walk dropped the caller's lock"
        );
        self.scenes[top].locked = false;
        assert!(
            self.scenes.iter().all(|s| !s.locked),
            "a group lock is still held"
        );
    }
}

impl UpdateTransforms for Model {
    type Scene = usize;
    type Item = usize;

    fn first_item(&mut self, scene: usize) -> Option<usize> {
        self.assert_locked(scene, "first_item");
        self.log.push(First(scene));
        self.scenes[scene].items.first().copied()
    }

    fn next(&mut self, item: usize) -> Option<usize> {
        self.log.push(Next(item));
        if self.items[item].unlinked {
            return None;
        }
        self.assert_item_locked(item, "next");
        let list = &self.scenes[self.items[item].scene].items;
        let at = list.iter().position(|&i| i == item).expect("linked");
        list.get(at + 1).copied()
    }

    fn update_group_resize(&mut self, group: usize) -> bool {
        self.log.push(Flag(group));
        self.items[group].resize_flag
    }

    fn source_removed(&mut self, item: usize) -> bool {
        self.assert_item_locked(item, "source_removed");
        self.log.push(Removed(item));
        self.items[item].removed
    }

    fn remove_internal(&mut self, item: usize) {
        self.assert_item_locked(item, "remove_internal");
        self.log.push(Remove(item));
        let scene = self.items[item].scene;
        self.scenes[scene].items.retain(|&i| i != item);
        self.items[item].unlinked = true;
    }

    fn push_removed(&mut self, item: usize) {
        assert!(self.items[item].unlinked, "pushed before the unlink");
        self.log.push(Push(item));
        self.removed.push(item);
    }

    fn is_group(&mut self, item: usize) -> bool {
        self.assert_item_locked(item, "is_group");
        self.log.push(IsGroup(item));
        self.items[item].group.is_some()
    }

    fn group_scene(&mut self, item: usize) -> usize {
        self.log.push(GroupScene(item));
        self.items[item].group.expect("a group item")
    }

    fn video_lock(&mut self, scene: usize) {
        assert!(!self.scenes[scene].locked, "scene {scene} locked twice");
        self.scenes[scene].locked = true;
        self.log.push(Lock(scene));
    }

    fn video_unlock(&mut self, scene: usize) {
        assert!(self.scenes[scene].locked, "unlock without the lock");
        self.scenes[scene].locked = false;
        self.log.push(Unlock(scene));
    }

    fn needs_transform_update(&mut self, item: usize, scene_size_changed: bool) -> bool {
        self.assert_item_locked(item, "needs_transform_update");
        self.log.push(Needs(item, scene_size_changed));
        self.items[item].pending || scene_size_changed
    }

    fn update_item_transform(&mut self, item: usize) {
        self.assert_item_locked(item, "update_item_transform");
        self.log.push(Update(item));
        self.items[item].pending = false;
    }

    fn resize_group(&mut self, group: usize, scene_size_changed: bool) {
        self.assert_item_locked(group, "resize_group");
        let own = self.items[group].group.expect("a group item");
        self.assert_locked(own, "resize_group");
        self.log.push(Resize(group, scene_size_changed));
    }
}

/// The calls the walk makes on an item that stays and is not a group.
fn idle(item: usize, size_changed: bool) -> [Call; 4] {
    [
        Removed(item),
        IsGroup(item),
        Needs(item, size_changed),
        Next(item),
    ]
}

#[test]
fn empty_scene_reads_only_its_first_item() {
    let mut m = Model::default();
    let top = m.scene();
    m.walk(top, false);
    assert_eq!(m.log, [First(top)]);
}

#[test]
fn unchanged_scene_does_no_work() {
    let mut m = Model::default();
    let top = m.scene();
    let a = m.item(top);
    let b = m.item(top);
    m.walk(top, false);
    let mut want = vec![First(top)];
    want.extend(idle(a, false));
    want.extend(idle(b, false));
    assert_eq!(m.log, want);
    assert!(m.removed.is_empty());
}

#[test]
fn removed_item_is_unlinked_after_its_next_is_read() {
    let mut m = Model::default();
    let top = m.scene();
    let a = m.item(top);
    let b = m.item(top);
    let c = m.item(top);
    m.items[b].removed = true;
    m.walk(top, false);
    let mut want = vec![First(top)];
    want.extend(idle(a, false));
    want.extend([Removed(b), Next(b), Remove(b), Push(b)]);
    want.extend(idle(c, false));
    assert_eq!(m.log, want);
    assert_eq!(m.removed, [b]);
    assert_eq!(m.scenes[top].items, [a, c]);
}

#[test]
fn removed_items_are_pushed_in_walk_order() {
    let mut m = Model::default();
    let top = m.scene();
    let a = m.item(top);
    let b = m.item(top);
    let c = m.item(top);
    for i in [a, b, c] {
        m.items[i].removed = true;
    }
    m.walk(top, false);
    assert_eq!(m.removed, [a, b, c]);
    assert!(m.scenes[top].items.is_empty());
    assert!(!m.log.iter().any(|c| matches!(c, Needs(..) | IsGroup(_))));
}

#[test]
fn pending_item_is_updated_and_top_scene_never_resizes() {
    let mut m = Model::default();
    let top = m.scene();
    let a = m.item(top);
    m.items[a].pending = true;
    m.walk(top, false);
    assert_eq!(
        m.log,
        [
            First(top),
            Removed(a),
            IsGroup(a),
            Needs(a, false),
            Update(a),
            Next(a)
        ]
    );
    assert!(!m.log.iter().any(|c| matches!(c, Flag(_) | Resize(..))));
}

#[test]
fn scene_size_change_reaches_every_item() {
    let mut m = Model::default();
    let top = m.scene();
    let a = m.item(top);
    let b = m.item(top);
    m.walk(top, true);
    assert_eq!(
        m.log,
        [
            First(top),
            Removed(a),
            IsGroup(a),
            Needs(a, true),
            Update(a),
            Next(a),
            Removed(b),
            IsGroup(b),
            Needs(b, true),
            Update(b),
            Next(b),
        ]
    );
}

#[test]
fn idle_group_is_walked_under_its_own_lock_and_not_resized() {
    let mut m = Model::default();
    let top = m.scene();
    let (g, own) = m.group(top);
    let child = m.item(own);
    m.walk(top, false);
    let mut want = vec![
        Removed(g),
        IsGroup(g),
        GroupScene(g),
        Lock(own),
        First(own),
        Flag(g),
    ];
    want.extend(idle(child, false));
    want.extend([Unlock(own), Needs(g, false), Next(g)]);
    want.insert(0, First(top));
    assert_eq!(m.log, want);
}

#[test]
fn group_child_update_resizes_the_group_before_unlock() {
    let mut m = Model::default();
    let top = m.scene();
    let (g, own) = m.group(top);
    let child = m.item(own);
    m.items[child].pending = true;
    m.walk(top, false);
    assert_eq!(
        m.log,
        [
            First(top),
            Removed(g),
            IsGroup(g),
            GroupScene(g),
            Lock(own),
            First(own),
            Flag(g),
            Removed(child),
            IsGroup(child),
            Needs(child, false),
            Update(child),
            Next(child),
            Resize(g, false),
            Unlock(own),
            Needs(g, false),
            Next(g),
        ]
    );
}

#[test]
fn group_resize_flag_alone_resizes_the_group() {
    let mut m = Model::default();
    let top = m.scene();
    let (g, own) = m.group(top);
    m.item(own);
    m.items[g].resize_flag = true;
    m.walk(top, false);
    assert_eq!(m.log.iter().filter(|c| matches!(c, Resize(..))).count(), 1);
    let resize = m.log.iter().position(|c| *c == Resize(g, false)).unwrap();
    let unlock = m.log.iter().position(|c| *c == Unlock(own)).unwrap();
    assert_eq!(resize + 1, unlock);
}

#[test]
fn empty_group_with_the_flag_still_resizes() {
    let mut m = Model::default();
    let top = m.scene();
    let (g, own) = m.group(top);
    m.items[g].resize_flag = true;
    m.walk(top, false);
    assert_eq!(
        m.log,
        [
            First(top),
            Removed(g),
            IsGroup(g),
            GroupScene(g),
            Lock(own),
            First(own),
            Flag(g),
            Resize(g, false),
            Unlock(own),
            Needs(g, false),
            Next(g),
        ]
    );
}

#[test]
fn group_removed_child_resizes_the_group() {
    let mut m = Model::default();
    let top = m.scene();
    let (g, own) = m.group(top);
    let child = m.item(own);
    let kept = m.item(own);
    m.items[child].removed = true;
    m.walk(top, false);
    assert_eq!(m.removed, [child]);
    assert_eq!(m.scenes[own].items, [kept]);
    assert!(m.log.contains(&Resize(g, false)));
}

#[test]
fn removed_group_is_not_walked() {
    let mut m = Model::default();
    let top = m.scene();
    let (g, own) = m.group(top);
    let child = m.item(own);
    m.items[g].removed = true;
    m.items[child].removed = true;
    m.walk(top, false);
    assert_eq!(m.log, [First(top), Removed(g), Next(g), Remove(g), Push(g)]);
    assert_eq!(m.removed, [g]);
}

#[test]
fn scene_size_change_reaches_group_children_and_the_resize() {
    let mut m = Model::default();
    let top = m.scene();
    let (g, own) = m.group(top);
    let child = m.item(own);
    m.walk(top, true);
    assert!(m.log.contains(&Needs(child, true)));
    assert!(m.log.contains(&Resize(g, true)));
    assert!(m.log.contains(&Needs(g, true)));
}

#[test]
fn nested_groups_are_walked_under_both_locks() {
    let mut m = Model::default();
    let top = m.scene();
    let (outer, outer_scene) = m.group(top);
    let (inner, inner_scene) = m.group(outer_scene);
    let leaf = m.item(inner_scene);
    m.items[leaf].pending = true;
    m.walk(top, false);
    assert_eq!(
        m.log,
        [
            First(top),
            Removed(outer),
            IsGroup(outer),
            GroupScene(outer),
            Lock(outer_scene),
            First(outer_scene),
            Flag(outer),
            Removed(inner),
            IsGroup(inner),
            GroupScene(inner),
            Lock(inner_scene),
            First(inner_scene),
            Flag(inner),
            Removed(leaf),
            IsGroup(leaf),
            Needs(leaf, false),
            Update(leaf),
            Next(leaf),
            Resize(inner, false),
            Unlock(inner_scene),
            Needs(inner, false),
            Next(inner),
            Unlock(outer_scene),
            Needs(outer, false),
            Next(outer),
        ]
    );
}

#[test]
fn inner_group_resize_alone_does_not_resize_the_outer_group() {
    // The inner resize changes the inner group item's size, but only its
    // own transform update (asked after the walk) turns the outer rebuild
    // on; here it reports no update, so the outer group stays.
    let mut m = Model::default();
    let top = m.scene();
    let (outer, outer_scene) = m.group(top);
    let (inner, inner_scene) = m.group(outer_scene);
    m.item(inner_scene);
    m.items[inner].resize_flag = true;
    m.walk(top, false);
    assert!(m.log.contains(&Resize(inner, false)));
    assert!(!m.log.contains(&Resize(outer, false)));
}

#[test]
fn removals_inside_groups_are_pushed_before_later_items() {
    let mut m = Model::default();
    let top = m.scene();
    let (g, own) = m.group(top);
    let child = m.item(own);
    let after = m.item(top);
    m.items[child].removed = true;
    m.items[after].removed = true;
    m.walk(top, false);
    assert_eq!(m.removed, [child, after]);
    assert_eq!(m.scenes[top].items, [g]);
}

#[test]
fn group_walk_with_a_group_reads_the_flag_after_the_first_item() {
    // Called directly for a group's scene (the recursion's shape), the
    // flag is read once, after the first item.
    let mut m = Model::default();
    let top = m.scene();
    let (g, own) = m.group(top);
    m.scenes[top].locked = true;
    m.scenes[own].locked = true;
    update_transforms(&mut m, own, Some(g), false);
    assert_eq!(m.log, [First(own), Flag(g)]);
}
