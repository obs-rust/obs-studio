//! Tier 1 mirrors test_scene_reorder_items2.c through the safe core. The
//! model is a scene and its groups' scenes (their linked item lists,
//! references, lock depths and whether they are dying), items (group flag,
//! own scene for a group, parent, list links, a position counted from their
//! group, whose source holds their hotkeys, whether they are active), the
//! order array, the recursion pairs and the `"reorder"` signal; the real
//! scenes, transforms, locks, hotkeys and signals stay Tier 2 and Tier 3.
use obs_scene::scene_reorder_items2::{Reorder, reorder_items2};
use std::cell::{Cell, RefCell};

/// Model ids: 0 is NULL.
const NULL: u32 = 0;
const SCENE: u32 = 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Call {
    WouldRecurse(u32, u32),
    Warn(u32, u32),
    GetRef(u32),
    AddRef(u32),
    Release(u32),
    Lock(u32),
    Unlock(u32),
    Check(u32),
    ParentGroup(u32, u32),
    RemoveGroupTransform(u32, u32),
    SetFirstItem(u32, u32),
    MoveHotkeys(u32, u32),
    SetPrev(u32, u32),
    SetNext(u32, u32),
    SetParent(u32, u32),
    MoveActiveChild(u32, u32, u32),
    ApplyGroupTransform(u32, u32),
    ResizeGroup(u32),
    Signal(u32),
}

#[derive(Clone, Debug, Default)]
struct Item {
    is_group: bool,
    /// For a group item: its own scene.
    group_scene: u32,
    parent: u32,
    next: u32,
    prev: u32,
    /// The item's position: in its scene, or counted from its group.
    pos: i32,
    /// The scene whose source registered the item's hotkeys.
    hotkeys: u32,
    /// The item has an active reference.
    active: bool,
}

#[derive(Clone, Debug, Default)]
struct Scene {
    first: u32,
    refs: i32,
    depth: u32,
    dying: bool,
    is_group: bool,
}

/// What a `"reorder"` saw: the scene its first item names, the scene's
/// list, and the scene's lock depth.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Seen {
    scene: u32,
    listed: Vec<u32>,
    depth: u32,
}

#[derive(Debug, Default)]
struct Model {
    /// Index 0 is the NULL item, never used.
    items: RefCell<Vec<Item>>,
    /// Index 0 is the NULL scene, never used.
    scenes: RefCell<Vec<Scene>>,
    /// The caller's array: (group, item).
    order: RefCell<Vec<(u32, u32)>>,
    /// The size the caller passed.
    size: Cell<usize>,
    /// (scene, item) pairs whose move would recurse.
    recurse: RefCell<Vec<(u32, u32)>>,
    /// Each scene's active children.
    children: RefCell<Vec<Vec<u32>>>,
    calls: RefCell<Vec<Call>>,
    signals: RefCell<Vec<Seen>>,
    /// What a handler could see that it must not.
    violations: RefCell<Vec<String>>,
    /// The highest lock depth any scene reached.
    max_depth: Cell<u32>,
}

fn opt(id: u32) -> Option<u32> {
    (id != NULL).then_some(id)
}

fn raw(id: Option<u32>) -> u32 {
    id.unwrap_or(NULL)
}

impl Model {
    /// SCENE, empty.
    fn new() -> Self {
        let model = Self::default();
        model.items.borrow_mut().push(Item::default());
        model.scenes.borrow_mut().push(Scene::default());
        model.children.borrow_mut().push(Vec::new());
        model.new_scene(false);
        model
    }

    fn new_scene(&self, is_group: bool) -> u32 {
        let mut scenes = self.scenes.borrow_mut();
        scenes.push(Scene {
            refs: 1,
            is_group,
            ..Scene::default()
        });
        self.children.borrow_mut().push(Vec::new());
        u32::try_from(scenes.len() - 1).unwrap()
    }

    /// A new item at the end of `scene`, its hotkeys with that scene.
    fn push(&self, scene: u32, pos: i32) -> u32 {
        let id = {
            let mut items = self.items.borrow_mut();
            items.push(Item {
                parent: scene,
                pos,
                hotkeys: scene,
                ..Item::default()
            });
            u32::try_from(items.len() - 1).unwrap()
        };
        let last = self.list(scene).last().copied().unwrap_or(NULL);
        self.set(id, |i| i.prev = last);
        if last == NULL {
            self.scenes.borrow_mut()[scene as usize].first = id;
        } else {
            self.set(last, |i| i.next = id);
        }
        id
    }

    /// A new group item at the end of `scene`, with an empty scene.
    fn push_group(&self, scene: u32, pos: i32) -> u32 {
        let group_scene = self.new_scene(true);
        let id = self.push(scene, pos);
        self.set(id, |i| {
            i.is_group = true;
            i.group_scene = group_scene;
        });
        id
    }

    fn group_scene_of(&self, group: u32) -> u32 {
        self.item(group).group_scene
    }

    fn item(&self, id: u32) -> Item {
        self.items.borrow()[id as usize].clone()
    }

    fn set(&self, id: u32, f: impl FnOnce(&mut Item)) {
        assert_ne!(id, NULL, "a write through a NULL item");
        f(&mut self.items.borrow_mut()[id as usize]);
    }

    fn scene(&self, id: u32) -> Scene {
        self.scenes.borrow()[id as usize].clone()
    }

    fn set_scene(&self, id: u32, f: impl FnOnce(&mut Scene)) {
        f(&mut self.scenes.borrow_mut()[id as usize]);
    }

    /// The scene's list, walked from its first item; each item's `prev`
    /// must point back.
    fn list(&self, scene: u32) -> Vec<u32> {
        let mut out = Vec::new();
        let mut prev = NULL;
        let mut cur = self.scenes.borrow()[scene as usize].first;
        while cur != NULL {
            assert!(out.len() < 64, "the list of scene {scene} loops");
            let item = self.item(cur);
            assert_eq!(item.prev, prev, "item {cur} links back to the wrong item");
            out.push(cur);
            prev = cur;
            cur = item.next;
        }
        out
    }

    /// The scene's items, each with its parent checked.
    fn assert_list(&self, scene: u32, expected: &[u32]) {
        assert_eq!(self.list(scene), expected, "the list of scene {scene}");
        for &item in expected {
            assert_eq!(self.item(item).parent, scene, "the parent of item {item}");
        }
    }

    /// The current order, as `build_current_order_info()` builds it.
    fn current(&self) -> Vec<(u32, u32)> {
        let mut out = Vec::new();
        for item in self.list(SCENE) {
            out.push((NULL, item));
            if self.item(item).is_group {
                for sub in self.list(self.group_scene_of(item)) {
                    out.push((item, sub));
                }
            }
        }
        out
    }

    /// Where the item is drawn: its position, plus its group's when it is in
    /// a group's scene.
    fn on_screen(&self, item: u32) -> i32 {
        let parent = self.item(item).parent;
        let group = self
            .items
            .borrow()
            .iter()
            .position(|g| g.is_group && g.group_scene == parent);
        group.map_or(self.item(item).pos, |g| {
            self.item(u32::try_from(g).unwrap()).pos + self.item(item).pos
        })
    }

    /// Code that runs now can walk every list: no group may hold itself.
    fn callback(&self, at: &str) {
        for id in 1..self.items.borrow().len() as u32 {
            let item = self.item(id);
            if !item.is_group {
                continue;
            }
            let mut cur = self.scene(item.group_scene).first;
            for _ in 0..64 {
                if cur == id {
                    let text = format!("{at}: group {id} is in itself");
                    self.violations.borrow_mut().push(text);
                    break;
                }
                if cur == NULL {
                    break;
                }
                cur = self.item(cur).next;
            }
        }
    }

    fn log(&self, call: Call) {
        self.calls.borrow_mut().push(call);
    }

    fn calls(&self) -> Vec<Call> {
        self.calls.borrow().clone()
    }

    fn clear(&self) {
        self.calls.borrow_mut().clear();
        self.signals.borrow_mut().clear();
    }

    fn call(&self, scene: Option<u32>, order: &[(u32, u32)], size: usize) -> bool {
        *self.order.borrow_mut() = order.to_vec();
        self.size.set(size);
        let result = reorder_items2(self, scene, !order.is_empty(), size);
        for scene in 1..self.scenes.borrow().len() {
            assert_eq!(
                self.scene(scene as u32).depth,
                0,
                "scene {scene} left locked"
            );
        }
        result
    }

    /// Every scene's references are back to one.
    fn assert_refs(&self) {
        for scene in 1..self.scenes.borrow().len() {
            assert_eq!(self.scene(scene as u32).refs, 1, "scene {scene} references");
        }
    }

    fn entry(&self, index: usize) -> (u32, u32) {
        assert!(index < self.size.get(), "entry {index} read past the size");
        self.order.borrow()[index]
    }
}

impl Reorder for Model {
    type Item = u32;
    type Scene = u32;

    fn entry_group(&self, index: usize) -> Option<u32> {
        opt(self.entry(index).0)
    }

    fn entry_item(&self, index: usize) -> Option<u32> {
        opt(self.entry(index).1)
    }

    fn is_group(&self, item: u32) -> bool {
        self.item(item).is_group
    }

    fn group_scene(&self, group: u32) -> u32 {
        self.group_scene_of(group)
    }

    fn parent(&self, item: u32) -> Option<u32> {
        opt(self.item(item).parent)
    }

    fn would_recurse(&self, to: u32, item: u32) -> bool {
        self.log(Call::WouldRecurse(to, item));
        self.recurse.borrow().contains(&(to, item))
    }

    fn warn_recursion(&self, item: u32, group: u32) {
        self.log(Call::Warn(item, group));
    }

    fn get_ref(&self, scene: u32) -> Option<u32> {
        self.log(Call::GetRef(scene));
        if self.scene(scene).dying {
            return None;
        }
        self.set_scene(scene, |s| s.refs += 1);
        Some(scene)
    }

    fn addref(&self, scene: u32) {
        self.log(Call::AddRef(scene));
        self.set_scene(scene, |s| s.refs += 1);
    }

    fn release(&self, scene: u32) {
        self.log(Call::Release(scene));
        self.set_scene(scene, |s| s.refs -= 1);
    }

    fn lock(&self, scene: u32) {
        self.log(Call::Lock(scene));
        self.set_scene(scene, |s| s.depth += 1);
        self.max_depth
            .set(self.max_depth.get().max(self.scene(scene).depth));
    }

    fn unlock(&self, scene: u32) {
        self.log(Call::Unlock(scene));
        assert!(self.scene(scene).depth > 0, "scene {scene} unlocked twice");
        self.set_scene(scene, |s| s.depth -= 1);
    }

    fn order_applies(&self, scene: u32) -> bool {
        self.log(Call::Check(scene));
        assert_eq!(self.scene(scene).depth, 1, "the check runs under the lock");
        let order = self.order.borrow()[..self.size.get()].to_vec();
        let current = self.current();
        // The Rust check: a different order of the scene's items, each once
        // (in any group).
        let mut items: Vec<u32> = order.iter().map(|&(_, item)| item).collect();
        let mut current_items: Vec<u32> = current.iter().map(|&(_, item)| item).collect();
        items.sort_unstable();
        current_items.sort_unstable();
        order != current && items == current_items
    }

    fn parent_group(&self, scene: u32, item: u32) -> Option<u32> {
        self.log(Call::ParentGroup(scene, item));
        if self.item(item).is_group {
            return None;
        }
        let parent = self.item(item).parent;
        self.list(scene)
            .into_iter()
            .find(|&g| self.item(g).is_group && self.group_scene_of(g) == parent)
    }

    fn remove_group_transform(&self, group: Option<u32>, item: u32) {
        self.log(Call::RemoveGroupTransform(raw(group), item));
        self.callback("remove_group_transform");
        if let Some(group) = group
            && self.item(item).parent != NULL
        {
            let offset = self.item(group).pos;
            self.set(item, |i| i.pos += offset);
        }
    }

    fn first_item(&self, scene: u32) -> Option<u32> {
        opt(self.scene(scene).first)
    }

    fn set_first_item(&self, scene: u32, item: Option<u32>) {
        self.log(Call::SetFirstItem(scene, raw(item)));
        // A group's scene is emptied before its own lock, under the scene's.
        assert!(
            self.scene(SCENE).depth > 0,
            "a list write without the scene's lock"
        );
        self.set_scene(scene, |s| s.first = raw(item));
    }

    fn in_group_run(&self, head: usize, index: usize) -> bool {
        let order = self.order.borrow();
        index < self.size.get() && order[index].0 == order[head].1
    }

    fn move_hotkeys(&self, parent: u32, item: u32) {
        self.log(Call::MoveHotkeys(parent, item));
        self.callback("move_hotkeys");
        self.set(item, |i| i.hotkeys = parent);
    }

    fn scene_is_group(&self, scene: u32) -> bool {
        self.scene(scene).is_group
    }

    fn set_prev(&self, item: u32, prev: Option<u32>) {
        self.log(Call::SetPrev(item, raw(prev)));
        self.set(item, |i| i.prev = raw(prev));
    }

    fn set_next(&self, item: u32, next: Option<u32>) {
        self.log(Call::SetNext(item, raw(next)));
        self.set(item, |i| i.next = raw(next));
    }

    fn set_parent(&self, item: u32, scene: u32) {
        self.log(Call::SetParent(item, scene));
        self.set(item, |i| i.parent = scene);
    }

    fn move_active_child(&self, from: Option<u32>, to: u32, item: u32) {
        self.log(Call::MoveActiveChild(raw(from), to, item));
        self.callback("move_active_child");
        if from == Some(to) || !self.item(item).active {
            return;
        }
        let mut children = self.children.borrow_mut();
        children[to as usize].push(item);
        if let Some(from) = from {
            let list = &mut children[from as usize];
            let at = list
                .iter()
                .position(|&c| c == item)
                .expect("an active child");
            list.remove(at);
        }
    }

    fn apply_group_transform(&self, item: u32, group: Option<u32>) {
        self.log(Call::ApplyGroupTransform(item, raw(group)));
        let offset = self.item(group.expect("a group")).pos;
        self.set(item, |i| i.pos -= offset);
        self.callback("apply_group_transform");
    }

    fn resize_group(&self, group: u32) {
        self.log(Call::ResizeGroup(group));
        self.callback("resize_group");
    }

    fn signal_reorder(&self, scene: u32) {
        self.log(Call::Signal(scene));
        let first = self.scene(scene).first;
        let target = self.item(first).parent;
        self.signals.borrow_mut().push(Seen {
            scene: target,
            listed: self.list(target),
            depth: self.scene(target).depth,
        });
    }
}

/// A NULL scene, a size of 0, a NULL array: false and no call.
#[test]
fn refuses_null_and_empty() {
    let m = Model::new();
    let a = m.push(SCENE, 1);
    let b = m.push(SCENE, 2);
    let order = [(NULL, b), (NULL, a)];
    assert!(!m.call(None, &order, 2));
    assert!(!m.call(Some(SCENE), &order, 0));
    assert!(!m.call(Some(SCENE), &[], 2));
    assert!(!m.call(None, &[], 0));
    assert!(m.calls().is_empty());
    m.assert_list(SCENE, &[a, b]);
    m.assert_refs();
}

/// The order the scene already has: false; the scene was locked for the
/// check and released, nothing written, no signal.
#[test]
fn refuses_the_current_order() {
    let m = Model::new();
    let a = m.push(SCENE, 1);
    let g = m.push_group(SCENE, 10);
    let gs = m.group_scene_of(g);
    let g1 = m.push(gs, 3);
    let same = [(NULL, a), (NULL, g), (g, g1)];
    assert!(!m.call(Some(SCENE), &same, 3));
    assert_eq!(
        m.calls(),
        [
            Call::GetRef(SCENE),
            Call::Lock(SCENE),
            Call::Check(SCENE),
            Call::Unlock(SCENE),
            Call::Release(SCENE),
        ]
    );
    assert!(m.signals.borrow().is_empty());
    m.assert_list(SCENE, &[a, g]);
    m.assert_list(gs, &[g1]);
    m.assert_refs();
}

/// An order the check refuses (an item left out): the same steps, false.
#[test]
fn refuses_an_order_the_check_refuses() {
    let m = Model::new();
    let a = m.push(SCENE, 1);
    let b = m.push(SCENE, 2);
    let c = m.push(SCENE, 3);
    assert!(!m.call(Some(SCENE), &[(NULL, c), (NULL, a)], 2));
    assert_eq!(m.calls().last(), Some(&Call::Release(SCENE)));
    assert!(
        !m.calls()
            .iter()
            .any(|c| matches!(c, Call::SetFirstItem(..)))
    );
    m.assert_list(SCENE, &[a, b, c]);
    m.assert_refs();
}

/// A dying scene: false after the failed reference, nothing locked.
#[test]
fn refuses_a_dying_scene() {
    let m = Model::new();
    let a = m.push(SCENE, 1);
    let b = m.push(SCENE, 2);
    m.set_scene(SCENE, |s| s.dying = true);
    assert!(!m.call(Some(SCENE), &[(NULL, b), (NULL, a)], 2));
    assert_eq!(m.calls(), [Call::GetRef(SCENE)]);
    m.assert_list(SCENE, &[a, b]);
}

/// A move into a group its item contains: the warning and false, before
/// anything else; entries before it are checked, entries after it are not.
/// An item already in the group, a group entry that is not a group, and a
/// NULL group or item are not checked.
#[test]
fn refuses_a_move_that_would_recurse() {
    let m = Model::new();
    let x = m.push(SCENE, 1);
    let g = m.push_group(SCENE, 10);
    let gs = m.group_scene_of(g);
    let inner = m.push(gs, 2);
    let y = m.push(SCENE, 3);
    let z = m.push(SCENE, 4);
    m.recurse.borrow_mut().push((gs, y));
    m.recurse.borrow_mut().push((gs, inner));
    m.recurse.borrow_mut().push((gs, z));
    let order = [
        (NULL, g),
        (g, inner),
        (x, x),
        (g, NULL),
        (g, x),
        (g, y),
        (g, z),
    ];
    assert!(!m.call(Some(SCENE), &order, order.len()));
    assert_eq!(
        m.calls(),
        [
            Call::WouldRecurse(gs, x),
            Call::WouldRecurse(gs, y),
            Call::Warn(y, g),
        ]
    );
    m.assert_list(SCENE, &[x, g, y, z]);
    m.assert_list(gs, &[inner]);
    m.assert_refs();

    // Only the first `size` entries are read.
    m.clear();
    let short = [
        (NULL, z),
        (NULL, g),
        (g, inner),
        (NULL, x),
        (NULL, y),
        (g, y),
    ];
    assert!(m.call(Some(SCENE), &short, 5));
    assert!(!m.calls().iter().any(|c| matches!(c, Call::Warn(..))));
    m.assert_list(SCENE, &[z, g, x, y]);
}

/// A top-level reorder: the exact steps, the new order, one "reorder" after
/// the unlock.
#[test]
fn reorders_the_scene() {
    let m = Model::new();
    let a = m.push(SCENE, 1);
    let b = m.push(SCENE, 2);
    let c = m.push(SCENE, 3);
    assert!(m.call(Some(SCENE), &[(NULL, c), (NULL, a), (NULL, b)], 3));
    let mut expected = vec![Call::GetRef(SCENE), Call::Lock(SCENE), Call::Check(SCENE)];
    for item in [c, a, b] {
        expected.push(Call::ParentGroup(SCENE, item));
        expected.push(Call::RemoveGroupTransform(NULL, item));
    }
    expected.push(Call::SetFirstItem(SCENE, c));
    let mut prev = NULL;
    for item in [c, a, b] {
        expected.push(Call::SetPrev(item, prev));
        expected.push(Call::SetNext(item, NULL));
        expected.push(Call::MoveActiveChild(SCENE, SCENE, item));
        expected.push(Call::SetParent(item, SCENE));
        if prev != NULL {
            expected.push(Call::SetNext(prev, item));
        }
        prev = item;
    }
    expected.extend([
        Call::Unlock(SCENE),
        Call::Signal(SCENE),
        Call::Release(SCENE),
    ]);
    assert_eq!(m.calls(), expected);
    m.assert_list(SCENE, &[c, a, b]);
    assert_eq!(
        *m.signals.borrow(),
        [Seen {
            scene: SCENE,
            listed: vec![c, a, b],
            depth: 0,
        }]
    );
    m.assert_refs();
}

/// Into a group: the exact steps of a group entry and its run.
#[test]
fn moves_items_into_a_group_step_by_step() {
    let m = Model::new();
    let a = m.push(SCENE, 1);
    let g = m.push_group(SCENE, 10);
    let gs = m.group_scene_of(g);
    let g1 = m.push(gs, 3);
    assert!(m.call(Some(SCENE), &[(NULL, g), (g, a), (g, g1)], 3));
    assert_eq!(
        m.calls(),
        [
            Call::WouldRecurse(gs, a),
            Call::GetRef(SCENE),
            Call::Lock(SCENE),
            Call::Check(SCENE),
            Call::ParentGroup(SCENE, a),
            Call::RemoveGroupTransform(NULL, a),
            Call::ParentGroup(SCENE, g1),
            Call::RemoveGroupTransform(g, g1),
            Call::SetFirstItem(SCENE, g),
            Call::SetFirstItem(gs, NULL),
            Call::AddRef(gs),
            Call::Lock(gs),
            Call::SetFirstItem(gs, a),
            Call::MoveHotkeys(gs, a),
            Call::SetPrev(a, NULL),
            Call::SetNext(a, NULL),
            Call::MoveActiveChild(SCENE, gs, a),
            Call::SetParent(a, gs),
            Call::ApplyGroupTransform(a, g),
            Call::MoveHotkeys(gs, g1),
            Call::SetPrev(g1, a),
            Call::SetNext(g1, NULL),
            Call::MoveActiveChild(gs, gs, g1),
            Call::SetParent(g1, gs),
            Call::SetNext(a, g1),
            Call::ApplyGroupTransform(g1, g),
            Call::ResizeGroup(g),
            Call::Unlock(gs),
            Call::Release(gs),
            Call::SetPrev(g, NULL),
            Call::SetNext(g, NULL),
            Call::MoveActiveChild(SCENE, SCENE, g),
            Call::SetParent(g, SCENE),
            Call::Unlock(SCENE),
            Call::Signal(SCENE),
            Call::Release(SCENE),
        ]
    );
    m.assert_list(SCENE, &[g]);
    m.assert_list(gs, &[a, g1]);
    assert_eq!(m.on_screen(a), 1);
    assert_eq!(m.on_screen(g1), 13);
    assert_eq!(m.max_depth.get(), 1);
    m.assert_refs();
}

/// Into, across and out of groups: lists, parents, positions, hotkeys,
/// active children, references, and one "reorder" on the scene each time.
#[test]
fn moves_items_between_groups() {
    let m = Model::new();
    let a = m.push(SCENE, 1);
    let b = m.push(SCENE, 2);
    let g = m.push_group(SCENE, 10);
    let h = m.push_group(SCENE, 20);
    let gs = m.group_scene_of(g);
    let hs = m.group_scene_of(h);
    let g1 = m.push(gs, 3);
    for item in [a, b, g, h] {
        m.set(item, |i| i.active = true);
        m.children.borrow_mut()[SCENE as usize].push(item);
    }
    m.set(g1, |i| i.active = true);
    m.children.borrow_mut()[gs as usize].push(g1);
    let screen = |m: &Model| [a, b, g1].map(|i| m.on_screen(i));
    let before = screen(&m);

    assert!(m.call(
        Some(SCENE),
        &[(NULL, g), (g, g1), (g, a), (g, b), (NULL, h)],
        5
    ));
    m.assert_list(SCENE, &[g, h]);
    m.assert_list(gs, &[g1, a, b]);
    m.assert_list(hs, &[]);
    assert_eq!(screen(&m), before);
    for item in [g1, a, b] {
        assert_eq!(m.item(item).hotkeys, gs);
    }
    assert_eq!(m.children.borrow()[gs as usize], [g1, a, b]);
    assert_eq!(m.children.borrow()[SCENE as usize], [g, h]);
    assert_eq!(m.signals.borrow().len(), 1);
    assert_eq!(m.signals.borrow()[0].scene, SCENE);
    m.assert_refs();

    m.clear();
    assert!(m.call(
        Some(SCENE),
        &[(NULL, g1), (NULL, h), (h, a), (NULL, g), (g, b)],
        5
    ));
    m.assert_list(SCENE, &[g1, h, g]);
    m.assert_list(hs, &[a]);
    m.assert_list(gs, &[b]);
    assert_eq!(screen(&m), before);
    assert_eq!(m.item(g1).hotkeys, SCENE);
    assert_eq!(m.item(a).hotkeys, hs);
    assert_eq!(m.item(b).hotkeys, gs);
    assert_eq!(m.children.borrow()[hs as usize], [a]);
    assert_eq!(m.children.borrow()[gs as usize], [b]);
    assert_eq!(m.signals.borrow().len(), 1);
    m.assert_refs();

    m.clear();
    assert!(m.call(
        Some(SCENE),
        &[(NULL, a), (NULL, b), (NULL, g1), (NULL, g), (NULL, h)],
        5
    ));
    m.assert_list(SCENE, &[a, b, g1, g, h]);
    m.assert_list(gs, &[]);
    m.assert_list(hs, &[]);
    assert_eq!(screen(&m), before);
    for item in [a, b, g1] {
        assert_eq!(m.item(item).hotkeys, SCENE);
    }
    // Top-level items' hotkeys are not moved again.
    assert!(
        !m.calls()
            .iter()
            .any(|c| matches!(c, Call::MoveHotkeys(_, item) if *item == g || *item == h))
    );
    assert_eq!(m.signals.borrow().len(), 1);
    m.assert_refs();
}

/// A group entry with no run empties the group's scene; the next top-level
/// entry follows the group.
#[test]
fn empties_a_group_without_a_run() {
    let m = Model::new();
    let g = m.push_group(SCENE, 10);
    let gs = m.group_scene_of(g);
    let g1 = m.push(gs, 3);
    assert!(m.call(Some(SCENE), &[(NULL, g), (NULL, g1)], 2));
    m.assert_list(SCENE, &[g, g1]);
    m.assert_list(gs, &[]);
    assert_eq!(m.on_screen(g1), 13);
    assert_eq!(m.item(g1).hotkeys, SCENE);
    assert!(m.calls().contains(&Call::ResizeGroup(g)));
    m.assert_refs();
}

/// Every order of `items`.
fn permutations(items: &[u32]) -> Vec<Vec<u32>> {
    if items.is_empty() {
        return vec![Vec::new()];
    }
    let mut out = Vec::new();
    for (index, &first) in items.iter().enumerate() {
        let mut rest = items.to_vec();
        rest.remove(index);
        for mut tail in permutations(&rest) {
            tail.insert(0, first);
            out.push(tail);
        }
    }
    out
}

/// #7954: handlers and sources that the call runs can walk the scenes. At none of
/// those points does a group hold itself: every order of two items, two
/// groups and an item of the first group, each item in the scene or in a
/// group.
#[test]
fn no_group_is_ever_in_itself() {
    let mut moved = 0;
    for choice in 0..27usize {
        for perm in permutations(&[0, 1, 2, 3, 4]) {
            let m = Model::new();
            let a = m.push(SCENE, 1);
            let g = m.push_group(SCENE, 10);
            let b = m.push(SCENE, 2);
            let h = m.push_group(SCENE, 20);
            let x = m.push(m.group_scene_of(g), 3);
            let ids = [a, b, x, g, h];
            let homes = [NULL, g, h];
            let home = |i: u32| match i {
                0 => homes[choice % 3],
                1 => homes[choice / 3 % 3],
                2 => homes[choice / 9],
                _ => NULL,
            };
            let mut order = Vec::new();
            for &top in perm.iter().filter(|&&i| home(i) == NULL) {
                let top = ids[top as usize];
                order.push((NULL, top));
                for &sub in perm.iter().filter(|&&i| home(i) == top) {
                    order.push((top, ids[sub as usize]));
                }
            }
            if order == m.current() {
                continue;
            }
            assert!(m.call(Some(SCENE), &order, order.len()));
            assert_eq!(m.current(), order);
            assert_eq!(*m.violations.borrow(), [""; 0], "{order:?}");
            moved += 1;
        }
    }
    assert!(moved > 3000, "{moved}");
}
