//! Tier 1 mirrors test_scene_insert_group.c through the safe core. The model
//! is a scene, another scene and the group scenes the call creates (their
//! linked item lists, references, active children and lock depths), items
//! (group flag, parent, list links, a position counted from their group,
//! whether they are active), the canvas reference and the `"item_add"`
//! signal; the real scenes, transforms, locks and signals stay Tier 2 and
//! Tier 3.
use obs_scene::scene_insert_group::{GroupInsert, insert_group};
use std::cell::{Cell, RefCell};

/// Model ids: 0 is NULL.
const NULL: u32 = 0;
const SCENE: u32 = 1;
const OTHER: u32 = 2;
/// The first group scene the call creates.
const GROUP_SCENE: u32 = 3;
const CANVAS: u32 = 7;
const NAME: u32 = 9;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Call {
    Parent(u32),
    IsGroup(u32),
    Canvas(u32),
    CreateGroupScene(u32, u32),
    CanvasRelease(u32),
    AddInternal(u32, u32, u32),
    SceneRelease(u32),
    Lock(u32),
    Unlock(u32),
    SetFirstItem(u32, u32),
    ItemAddref(u32),
    UpdateTransform(u32),
    Detach(u32),
    SetNext(u32, u32),
    SetPrev(u32, u32),
    SetParent(u32, u32),
    MoveActiveChild(u32, u32, u32),
    ApplyGroupTransform(u32, u32),
    ResizeGroup(u32),
    SignalItemAdd(u32, u32),
    Discard(u32),
    ItemRelease(u32),
}

#[derive(Clone, Debug, Default)]
struct Item {
    is_group: bool,
    parent: u32,
    next: u32,
    prev: u32,
    /// The item's position: in its scene, or counted from its group.
    pos: i32,
    /// For a group item: its own scene.
    group_scene: u32,
    /// The item has an active reference.
    active: bool,
    refs: i32,
}

#[derive(Clone, Debug, Default)]
struct Scene {
    first: u32,
    refs: i32,
    name: u32,
    canvas: u32,
}

/// What an `"item_add"` saw: its scene and item, the scene's list and the
/// group's list then, and the lock depths of the scene and the group's
/// scene.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Seen {
    scene: u32,
    item: u32,
    listed: Vec<u32>,
    group_listed: Vec<u32>,
    locks: [u32; 2],
}

/// A call that runs handlers or a source's callbacks for an item: while the
/// items are still in the scene, or when they are in the group. `Added` is the
/// group's `"item_add"`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum At {
    InScene(u32),
    InGroup(u32),
    Added,
}

/// What a handler does in such a call.
#[derive(Clone, Copy, Debug)]
enum Act {
    /// `obs_sceneitem_remove(item)`.
    Remove(u32),
    /// Moves the item into the other scene (another group's, say).
    MoveAway(u32),
    /// Moves the item into the new group.
    Join(u32),
    /// Moves the item to the front of its scene.
    ToFront(u32),
    /// Changes the item's position.
    Place(u32, i32),
}

#[derive(Debug, Default)]
struct Model {
    /// What a handler could see that it must not.
    violations: RefCell<Vec<String>>,
    /// Items that a handler removed.
    gone: RefCell<Vec<u32>>,
    hook: Cell<Option<(At, Act)>>,
    /// Index 0 is the NULL item, never used.
    items: RefCell<Vec<Item>>,
    /// Index 0 is the NULL scene, never used.
    scenes: RefCell<Vec<Scene>>,
    /// The caller's array.
    array: RefCell<Vec<u32>>,
    /// How often the array was read.
    reads: Cell<usize>,
    /// The canvas's references taken by the call.
    canvas_refs: Cell<i32>,
    /// Each scene's active children.
    children: RefCell<Vec<Vec<u32>>>,
    depth: RefCell<Vec<u32>>,
    /// `obs_scene_add_internal()` gives NULL.
    add_fails: Cell<bool>,
    /// The item that leaves its scene while the scene's lock is waited for.
    leaves: Cell<Option<u32>>,
    /// The item that another thread moves into the new group meanwhile.
    joins: Cell<Option<u32>>,
    calls: RefCell<Vec<(Call, [u32; 2])>>,
    signals: RefCell<Vec<Seen>>,
}

impl Model {
    /// SCENE and OTHER, empty.
    fn new() -> Self {
        let model = Self::default();
        model.items.borrow_mut().push(Item::default());
        for _ in 0..3 {
            model.new_scene();
        }
        model
    }

    fn new_scene(&self) -> u32 {
        let mut scenes = self.scenes.borrow_mut();
        scenes.push(Scene {
            refs: 1,
            canvas: CANVAS,
            ..Scene::default()
        });
        self.children.borrow_mut().push(Vec::new());
        self.depth.borrow_mut().push(0);
        u32::try_from(scenes.len() - 1).unwrap()
    }

    /// A new item at the end of `scene`.
    fn push(&self, scene: u32, pos: i32) -> u32 {
        let id = {
            let mut items = self.items.borrow_mut();
            items.push(Item {
                parent: scene,
                pos,
                ..Item::default()
            });
            u32::try_from(items.len() - 1).unwrap()
        };
        self.link_after(scene, id, self.list(scene).last().copied());
        id
    }

    /// Links `item` after `after` in `scene`, first for `None` (as
    /// `attach_sceneitem()` and `obs_scene_add_internal()` do).
    fn link_after(&self, scene: u32, item: u32, after: Option<u32>) {
        let next = match after {
            Some(after) => self.item(after).next,
            None => self.scenes.borrow()[scene as usize].first,
        };
        self.set(item, |i| {
            i.prev = after.unwrap_or(NULL);
            i.next = next;
            i.parent = scene;
        });
        if next != NULL {
            self.set(next, |i| i.prev = item);
        }
        match after {
            Some(after) => self.set(after, |i| i.next = item),
            None => self.scenes.borrow_mut()[scene as usize].first = item,
        }
    }

    fn item(&self, id: u32) -> Item {
        self.items.borrow()[id as usize].clone()
    }

    fn set(&self, id: u32, f: impl FnOnce(&mut Item)) {
        f(&mut self.items.borrow_mut()[id as usize]);
    }

    fn scene(&self, id: u32) -> Scene {
        self.scenes.borrow()[id as usize].clone()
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

    fn locks(&self) -> [u32; 2] {
        let depth = self.depth.borrow();
        [
            depth[SCENE as usize],
            depth.get(GROUP_SCENE as usize).copied().unwrap_or(0),
        ]
    }

    fn log(&self, call: Call) {
        let locks = self.locks();
        self.calls.borrow_mut().push((call, locks));
    }

    fn calls(&self) -> Vec<Call> {
        self.calls.borrow().iter().map(|(call, _)| *call).collect()
    }

    fn clear(&self) {
        self.calls.borrow_mut().clear();
    }

    /// The model's scene count, for "nothing was created".
    fn scene_count(&self) -> usize {
        self.scenes.borrow().len()
    }

    /// Where the item is drawn: its position, plus its group's when it is in
    /// a group's scene.
    fn on_screen(&self, item: u32) -> i32 {
        let it = self.item(item);
        let group = self
            .items
            .borrow()
            .iter()
            .position(|g| g.is_group && g.group_scene == it.parent && it.parent != NULL);
        group.map_or(it.pos, |g| {
            self.item(u32::try_from(g).unwrap()).pos + it.pos
        })
    }

    /// `detach_sceneitem()`, link for link.
    fn unlink(&self, item: u32) {
        let it = self.item(item);
        if it.prev == NULL {
            self.scenes.borrow_mut()[it.parent as usize].first = it.next;
        } else {
            self.set(it.prev, |p| p.next = it.next);
        }
        if it.next != NULL {
            self.set(it.next, |n| n.prev = it.prev);
        }
        self.set(item, |i| i.parent = NULL);
    }

    /// The list as a walk finds it, for at most 64 items.
    fn walk(&self, scene: u32) -> Vec<u32> {
        let mut out = Vec::new();
        let mut cur = self.scene(scene).first;
        while cur != NULL && out.len() < 64 {
            out.push(cur);
            cur = self.item(cur).next;
        }
        out
    }

    /// Code that runs now can walk every list: no group may hold itself, and
    /// each item is in one list, once, the one of its parent.
    fn callback(&self, at: &str, hook: Option<At>) {
        let lists: Vec<Vec<u32>> = (0..self.scene_count())
            .map(|scene| self.walk(scene as u32))
            .collect();
        for id in 1..self.items.borrow().len() as u32 {
            if self.gone.borrow().contains(&id) {
                continue;
            }
            let item = self.item(id);
            if item.is_group && lists[item.group_scene as usize].contains(&id) {
                let text = format!("{at}: group {id} is in itself");
                self.violations.borrow_mut().push(text);
            }
            let found: Vec<u32> = lists
                .iter()
                .enumerate()
                .flat_map(|(scene, list)| {
                    list.iter().filter(|&&i| i == id).map(move |_| scene as u32)
                })
                .collect();
            if found != [item.parent] {
                let text = format!("{at}: item {id} of scene {} is in {found:?}", item.parent);
                self.violations.borrow_mut().push(text);
            }
        }
        if let Some((when, act)) = self.hook.get()
            && Some(when) == hook
        {
            self.hook.set(None);
            self.act(act);
        }
    }

    fn act(&self, act: Act) {
        match act {
            Act::Remove(item) => {
                let parent = self.item(item).parent as usize;
                self.children.borrow_mut()[parent].retain(|&i| i != item);
                self.unlink(item);
                self.set(item, |i| i.refs -= 1);
                self.gone.borrow_mut().push(item);
            }
            Act::MoveAway(item) => {
                self.unlink(item);
                self.link_after(OTHER, item, None);
            }
            Act::Join(item) => {
                self.unlink(item);
                self.link_after(GROUP_SCENE, item, None);
            }
            Act::ToFront(item) => {
                let parent = self.item(item).parent;
                self.unlink(item);
                self.link_after(parent, item, None);
            }
            Act::Place(item, pos) => self.set(item, |i| i.pos = pos),
        }
    }

    fn call(&self, scene: Option<u32>, array: &[u32], count: usize) -> Option<u32> {
        *self.array.borrow_mut() = array.to_vec();
        insert_group(self, scene, NAME, !array.is_empty(), count)
    }
}

impl GroupInsert for Model {
    type Item = u32;
    type Scene = u32;
    type Canvas = u32;
    type Name = u32;

    fn item_at(&self, index: usize) -> u32 {
        self.reads.set(self.reads.get() + 1);
        self.array.borrow()[index]
    }

    fn parent(&self, item: u32) -> u32 {
        self.log(Call::Parent(item));
        self.item(item).parent
    }

    fn is_group(&self, item: u32) -> bool {
        self.log(Call::IsGroup(item));
        self.item(item).is_group
    }

    fn canvas(&self, scene: u32) -> u32 {
        self.log(Call::Canvas(scene));
        self.canvas_refs.set(self.canvas_refs.get() + 1);
        self.scene(scene).canvas
    }

    fn create_group_scene(&self, canvas: u32, name: u32) -> u32 {
        self.log(Call::CreateGroupScene(canvas, name));
        let id = self.new_scene();
        self.scenes.borrow_mut()[id as usize].name = name;
        id
    }

    fn canvas_release(&self, canvas: u32) {
        self.log(Call::CanvasRelease(canvas));
        self.canvas_refs.set(self.canvas_refs.get() - 1);
    }

    fn add_internal(&self, scene: u32, group_scene: u32, insert_after: Option<u32>) -> Option<u32> {
        self.log(Call::AddInternal(
            scene,
            group_scene,
            insert_after.unwrap_or(NULL),
        ));
        if self.add_fails.get() {
            return None;
        }
        let id = {
            let mut items = self.items.borrow_mut();
            items.push(Item {
                is_group: true,
                group_scene,
                // The scene's reference, and the caller's.
                refs: 2,
                ..Item::default()
            });
            u32::try_from(items.len() - 1).unwrap()
        };
        // The item holds a reference to the group's scene.
        self.scenes.borrow_mut()[group_scene as usize].refs += 1;
        // obs_scene_add_internal() appends with no insert_after.
        let after = insert_after.or_else(|| self.list(scene).last().copied());
        self.link_after(scene, id, after);
        Some(id)
    }

    fn first_item(&self, scene: u32) -> Option<u32> {
        assert_eq!(self.depth.borrow()[scene as usize], 1);
        Some(self.scenes.borrow()[scene as usize].first).filter(|&item| item != NULL)
    }

    fn discard(&self, group: u32) {
        self.log(Call::Discard(group));
        self.unlink(group);
    }

    fn item_release(&self, item: u32) {
        self.log(Call::ItemRelease(item));
        self.set(item, |i| i.refs -= 1);
    }

    fn scene_release(&self, scene: u32) {
        self.log(Call::SceneRelease(scene));
        self.scenes.borrow_mut()[scene as usize].refs -= 1;
    }

    fn lock(&self, scene: u32) {
        self.log(Call::Lock(scene));
        if let Some(item) = self.leaves.take() {
            self.unlink(item);
        }
        if let Some(item) = self.joins.take() {
            self.unlink(item);
            self.link_after(GROUP_SCENE, item, None);
        }
        self.depth.borrow_mut()[scene as usize] += 1;
    }

    fn unlock(&self, scene: u32) {
        self.log(Call::Unlock(scene));
        let mut depth = self.depth.borrow_mut();
        assert!(depth[scene as usize] > 0, "unlocked before it was locked");
        depth[scene as usize] -= 1;
    }

    fn set_first_item(&self, scene: u32, item: u32) {
        self.log(Call::SetFirstItem(scene, item));
        self.scenes.borrow_mut()[scene as usize].first = item;
    }

    fn item_addref(&self, item: u32) {
        self.log(Call::ItemAddref(item));
        self.set(item, |i| i.refs += 1);
    }

    fn update_transform(&self, item: u32) {
        self.log(Call::UpdateTransform(item));
        self.callback("update_transform", Some(At::InScene(item)));
    }

    fn detach(&self, item: u32) {
        self.log(Call::Detach(item));
        self.unlink(item);
    }

    fn set_next(&self, item: u32, next: Option<u32>) {
        let next = next.unwrap_or(NULL);
        self.log(Call::SetNext(item, next));
        self.set(item, |i| i.next = next);
    }

    fn set_prev(&self, item: u32, prev: Option<u32>) {
        let prev = prev.unwrap_or(NULL);
        self.log(Call::SetPrev(item, prev));
        self.set(item, |i| i.prev = prev);
    }

    fn set_parent(&self, item: u32, scene: u32) {
        self.log(Call::SetParent(item, scene));
        self.set(item, |i| i.parent = scene);
    }

    fn move_active_child(&self, from: u32, to: u32, item: u32) {
        self.log(Call::MoveActiveChild(from, to, item));
        self.callback("move_active_child", None);
        if from == to || !self.item(item).active {
            return;
        }
        let mut children = self.children.borrow_mut();
        children[to as usize].push(item);
        children[from as usize].retain(|&i| i != item);
    }

    fn apply_group_transform(&self, item: u32, group: u32) {
        self.log(Call::ApplyGroupTransform(item, group));
        let offset = self.item(group).pos;
        self.set(item, |item| item.pos -= offset);
        self.callback("apply_group_transform", Some(At::InGroup(item)));
    }

    fn resize_group(&self, group: u32) {
        self.log(Call::ResizeGroup(group));
        self.callback("resize_group", None);
        // The content starts at the group's origin, and the group moves so
        // the content stays where it is drawn.
        let inner = self.list(self.item(group).group_scene);
        let Some(min) = inner.iter().map(|&i| self.item(i).pos).min() else {
            return;
        };
        for i in inner {
            self.set(i, |i| i.pos -= min);
        }
        self.set(group, |g| g.pos += min);
    }

    fn signal_item_add(&self, scene: u32, item: u32) {
        self.log(Call::SignalItemAdd(scene, item));
        let seen = Seen {
            scene,
            item,
            listed: self.list(scene),
            group_listed: self.list(self.item(item).group_scene),
            locks: self.locks(),
        };
        self.signals.borrow_mut().push(seen);
        self.callback("signal_item_add", Some(At::Added));
    }
}

/// A NULL scene: NULL, before the array is read or anything is created.
#[test]
fn null_scene_returns_null() {
    let m = Model::new();
    let a = m.push(OTHER, 0);

    assert_eq!(m.call(None, &[a], 1), None);
    assert_eq!(m.call(None, &[a], 0), None);
    assert_eq!(m.call(None, &[], 0), None);

    assert!(m.calls().is_empty());
    assert_eq!(m.reads.get(), 0);
    assert_eq!(m.scene_count(), 3);
    assert_eq!(m.list(OTHER), [a]);
}

/// An item of another scene, a group or an item of a group: NULL, after
/// the checks of the items from the last one back to the refused one, and
/// nothing created, locked or signalled.
#[test]
fn refuses_foreign_items_and_groups() {
    let m = Model::new();
    let a = m.push(SCENE, 0);
    let b = m.push(SCENE, 10);
    let group = m.push(SCENE, 20);
    m.set(group, |g| {
        g.is_group = true;
    });
    let foreign = m.push(OTHER, 0);
    let before = (m.list(SCENE), m.list(OTHER));

    assert_eq!(m.call(Some(SCENE), &[a, b, foreign], 3), None);
    assert_eq!(m.calls(), [Call::Parent(foreign)]);
    m.clear();

    assert_eq!(m.call(Some(SCENE), &[foreign, a, b], 3), None);
    assert_eq!(
        m.calls(),
        [
            Call::Parent(b),
            Call::IsGroup(b),
            Call::Parent(a),
            Call::IsGroup(a),
            Call::Parent(foreign),
        ]
    );
    m.clear();

    assert_eq!(m.call(Some(SCENE), &[a, group, b], 3), None);
    assert_eq!(
        m.calls(),
        [
            Call::Parent(b),
            Call::IsGroup(b),
            Call::Parent(group),
            Call::IsGroup(group),
        ]
    );

    assert_eq!((m.list(SCENE), m.list(OTHER)), before);
    assert_eq!(m.scene_count(), 3);
    assert_eq!(m.canvas_refs.get(), 0);
    assert!(m.signals.borrow().is_empty());
}

/// No items (a NULL array, or a count of 0 whatever the array holds): the
/// group scene is created and the group added at the end, the creation
/// reference and the caller's reference to the item released, and nothing
/// else: no lock, no signal.
#[test]
fn without_items_appends_an_empty_group() {
    let m = Model::new();
    let first = m.push(SCENE, 0);
    let foreign = m.push(OTHER, 0);

    let a = m.call(Some(SCENE), &[], 0).unwrap();
    assert_eq!(
        m.calls(),
        [
            Call::Canvas(SCENE),
            Call::CreateGroupScene(CANVAS, NAME),
            Call::CanvasRelease(CANVAS),
            Call::AddInternal(SCENE, GROUP_SCENE, NULL),
            Call::SceneRelease(GROUP_SCENE),
            Call::ItemRelease(a),
        ]
    );
    m.clear();
    let b = m.call(Some(SCENE), &[first], 0).unwrap();
    let c = m.call(Some(SCENE), &[foreign], 0).unwrap();
    assert_eq!(m.reads.get(), 0);
    assert!(
        m.calls()
            .iter()
            .all(|call| !matches!(call, Call::Lock(_) | Call::Parent(_)))
    );

    assert_eq!(m.list(SCENE), [first, a, b, c]);
    for (group, scene) in [(a, 3), (b, 4), (c, 5)] {
        assert_eq!(m.item(group).group_scene, scene);
        assert!(m.list(scene).is_empty());
        assert_eq!(m.scene(scene).refs, 1, "held only by the group item");
        assert_eq!(m.scene(scene).name, NAME);
    }
    assert_eq!(m.list(OTHER), [foreign]);
    assert_eq!(m.canvas_refs.get(), 0);
    assert!(m.signals.borrow().is_empty());
}

/// The items move into the group's scene in the array's order; the group
/// takes the place of the array's last item; one "item_add" after the move
/// and the unlocks.
#[test]
fn moves_items_in_array_order() {
    let m = Model::new();
    let w0 = m.push(SCENE, 0);
    let a = m.push(SCENE, 10);
    let x = m.push(SCENE, 20);
    let b = m.push(SCENE, 30);
    let c = m.push(SCENE, 40);
    let y = m.push(SCENE, 50);

    let group = m.call(Some(SCENE), &[c, w0, a], 3).unwrap();

    assert_eq!(m.list(GROUP_SCENE), [c, w0, a]);
    for item in [c, w0, a] {
        assert_eq!(m.item(item).parent, GROUP_SCENE);
    }
    assert_eq!(m.list(SCENE), [group, x, b, y]);
    assert_eq!(m.item(group).parent, SCENE);
    assert_eq!(m.scene(GROUP_SCENE).refs, 1);
    assert_eq!(m.canvas_refs.get(), 0);
    assert_eq!(
        *m.signals.borrow(),
        [Seen {
            scene: SCENE,
            item: group,
            listed: vec![group, x, b, y],
            group_listed: vec![c, w0, a],
            locks: [0, 0],
        }]
    );
    assert_eq!(m.locks(), [0, 0]);
}

/// One item in the middle: the group takes its place.
#[test]
fn one_item_in_the_middle() {
    let m = Model::new();
    let a = m.push(SCENE, 0);
    let b = m.push(SCENE, 10);
    let c = m.push(SCENE, 20);

    let group = m.call(Some(SCENE), &[b], 1).unwrap();

    assert_eq!(m.list(SCENE), [a, group, c]);
    assert_eq!(m.list(GROUP_SCENE), [b]);
    assert_eq!(m.signals.borrow().len(), 1);
}

/// The calls in order, each with the lock depths of the scene
/// and the group's scene when it starts.
#[test]
fn call_order_and_locks() {
    let m = Model::new();
    let a = m.push(SCENE, 0);
    let b = m.push(SCENE, 10);
    let g = 3; // the group item: the next item id

    let group = m.call(Some(SCENE), &[b, a], 2).unwrap();
    assert_eq!(group, g);

    let gs = GROUP_SCENE;
    assert_eq!(
        *m.calls.borrow(),
        [
            (Call::Parent(a), [0, 0]),
            (Call::IsGroup(a), [0, 0]),
            (Call::Parent(b), [0, 0]),
            (Call::IsGroup(b), [0, 0]),
            (Call::Canvas(SCENE), [0, 0]),
            (Call::CreateGroupScene(CANVAS, NAME), [0, 0]),
            (Call::CanvasRelease(CANVAS), [0, 0]),
            (Call::AddInternal(SCENE, gs, a), [0, 0]),
            (Call::Lock(SCENE), [0, 0]),
            (Call::Lock(gs), [1, 0]),
            (Call::Parent(g), [1, 1]),
            (Call::Parent(b), [1, 1]),
            (Call::Parent(a), [1, 1]),
            (Call::ItemAddref(b), [1, 1]),
            (Call::ItemAddref(a), [1, 1]),
            (Call::Parent(a), [1, 1]),
            (Call::UpdateTransform(a), [1, 1]),
            (Call::Parent(b), [1, 1]),
            (Call::UpdateTransform(b), [1, 1]),
            (Call::Parent(g), [1, 1]),
            (Call::Parent(b), [1, 1]),
            (Call::Parent(a), [1, 1]),
            (Call::Detach(a), [1, 1]),
            (Call::Detach(b), [1, 1]),
            (Call::SetNext(b, a), [1, 1]),
            (Call::SetPrev(a, b), [1, 1]),
            (Call::SetParent(b, gs), [1, 1]),
            (Call::SetNext(a, NULL), [1, 1]),
            (Call::SetParent(a, gs), [1, 1]),
            (Call::SetPrev(b, NULL), [1, 1]),
            (Call::SetFirstItem(gs, b), [1, 1]),
            (Call::Parent(g), [1, 1]),
            (Call::Parent(b), [1, 1]),
            (Call::MoveActiveChild(SCENE, gs, b), [1, 1]),
            (Call::Parent(g), [1, 1]),
            (Call::Parent(a), [1, 1]),
            (Call::MoveActiveChild(SCENE, gs, a), [1, 1]),
            (Call::Parent(g), [1, 1]),
            (Call::Parent(b), [1, 1]),
            (Call::ApplyGroupTransform(b, g), [1, 1]),
            (Call::Parent(g), [1, 1]),
            (Call::Parent(a), [1, 1]),
            (Call::ApplyGroupTransform(a, g), [1, 1]),
            (Call::Parent(g), [1, 1]),
            (Call::ResizeGroup(g), [1, 1]),
            (Call::Parent(g), [1, 1]),
            (Call::Unlock(gs), [1, 1]),
            (Call::Unlock(SCENE), [1, 0]),
            (Call::SignalItemAdd(SCENE, g), [0, 0]),
            (Call::Lock(SCENE), [0, 0]),
            (Call::Parent(g), [1, 0]),
            (Call::Unlock(SCENE), [1, 0]),
            (Call::SceneRelease(gs), [0, 0]),
            (Call::ItemRelease(g), [0, 0]),
            (Call::ItemRelease(b), [0, 0]),
            (Call::ItemRelease(a), [0, 0]),
        ]
    );
    assert_eq!(m.item(g).refs, 1);
}

/// Each moved item is drawn where it was; the group sits where its content
/// starts.
#[test]
fn keeps_items_where_they_are_drawn() {
    let m = Model::new();
    let a = m.push(SCENE, 30);
    let b = m.push(SCENE, 12);
    let c = m.push(SCENE, 70);
    let before: Vec<i32> = [a, b, c].iter().map(|&i| m.on_screen(i)).collect();

    let group = m.call(Some(SCENE), &[a, b, c], 3).unwrap();

    let after: Vec<i32> = [a, b, c].iter().map(|&i| m.on_screen(i)).collect();
    assert_eq!(after, before);
    assert_eq!(m.item(group).pos, 12);
    assert_eq!(m.item(b).pos, 0);
}

/// An active item's active-child link moves to the group's scene; an
/// inactive one's move still asks, and leaves the links alone.
#[test]
fn active_children_follow_the_items() {
    let m = Model::new();
    let shown = m.push(SCENE, 0);
    let hidden = m.push(SCENE, 10);
    m.set(shown, |i| i.active = true);
    m.children.borrow_mut()[SCENE as usize].push(shown);

    m.call(Some(SCENE), &[shown, hidden], 2).unwrap();

    assert_eq!(m.children.borrow()[GROUP_SCENE as usize], [shown]);
    assert!(m.children.borrow()[SCENE as usize].is_empty());
    assert!(
        m.calls()
            .contains(&Call::MoveActiveChild(SCENE, GROUP_SCENE, hidden))
    );
}

/// No group item from `obs_scene_add_internal()`: NULL, with the items where
/// they were and the group's scene released. The C read through it.
#[test]
fn a_refused_group_item_answers_null() {
    for with_items in [false, true] {
        let m = Model::new();
        let a = m.push(SCENE, 0);
        m.add_fails.set(true);

        let items: &[u32] = if with_items { &[a] } else { &[] };
        assert_eq!(m.call(Some(SCENE), items, items.len()), None);

        assert_eq!(m.list(SCENE), [a]);
        assert_eq!(m.calls().last(), Some(&Call::SceneRelease(GROUP_SCENE)));
        assert_eq!(m.scene(GROUP_SCENE).refs, 0);
        assert!(m.signals.borrow().is_empty());
        assert_eq!(m.locks(), [0, 0]);
    }
}

/// #7739: an item left the scene before the lock was free. The group is taken
/// out again without a signal, both its references are released, and the other
/// items stay where they are.
#[test]
fn an_item_that_left_while_waiting_answers_null() {
    for gone in 0..3 {
        let m = Model::new();
        let items = [m.push(SCENE, 1), m.push(SCENE, 2), m.push(SCENE, 3)];
        let last = m.push(SCENE, 4);
        m.leaves.set(Some(items[gone]));

        assert_eq!(m.call(Some(SCENE), &items, 3), None);

        let mut left = items.to_vec();
        left.remove(gone);
        left.push(last);
        assert_eq!(m.list(SCENE), left);
        assert!(m.signals.borrow().is_empty());
        let group = u32::try_from(m.items.borrow().len() - 1).unwrap();
        assert_eq!((m.item(group).refs, m.item(group).parent), (0, NULL));
        let calls = m.calls.borrow().clone();
        assert!(calls.contains(&(Call::Discard(group), [1, 1])));
        assert!(calls.contains(&(Call::ItemRelease(group), [0, 0])));
        assert!(!calls.iter().any(|(c, _)| matches!(c, Call::Detach(_))));
        assert_eq!(m.locks(), [0, 0]);
    }
}

/// The group item itself left before the lock was free: whoever took it out
/// released the scene's reference, so only the caller's is released.
#[test]
fn a_group_that_left_while_waiting_answers_null() {
    let m = Model::new();
    let a = m.push(SCENE, 1);
    let group = a + 1;
    m.leaves.set(Some(group));

    assert_eq!(m.call(Some(SCENE), &[a], 1), None);

    assert_eq!(m.list(SCENE), [a]);
    assert_eq!(m.item(group).refs, 1);
    assert!(!m.calls().contains(&Call::Discard(group)));
    assert!(m.signals.borrow().is_empty());
    assert_eq!(m.locks(), [0, 0]);
}

/// #7739: another thread moved an item into the new group before the lock was
/// free. It follows the array's items; the C lost it.
#[test]
fn an_item_that_joined_while_waiting_stays_in_the_group() {
    let m = Model::new();
    let items = [m.push(SCENE, 1), m.push(SCENE, 2)];
    let joins = m.push(SCENE, 3);
    m.joins.set(Some(joins));

    let group = m.call(Some(SCENE), &items, 2).unwrap();

    assert_eq!(m.list(SCENE), [group]);
    assert_eq!(m.list(GROUP_SCENE), [items[0], items[1], joins]);
    assert_eq!(m.locks(), [0, 0]);
}

/// A group that an item joined is not taken out again, though one of the
/// array's items left: it would take the other item with it.
#[test]
fn a_group_that_an_item_joined_stays() {
    let m = Model::new();
    let items = [m.push(SCENE, 1), m.push(SCENE, 2)];
    let joins = m.push(SCENE, 3);
    m.joins.set(Some(joins));
    m.leaves.set(Some(items[0]));

    assert_eq!(m.call(Some(SCENE), &items, 2), None);

    let group = joins + 1;
    assert_eq!(m.list(SCENE), [items[1], group]);
    assert_eq!(m.list(GROUP_SCENE), [joins]);
    assert_eq!(m.item(group).refs, 1);
    assert_eq!(m.signals.borrow().len(), 1);
    assert_eq!(m.locks(), [0, 0]);
}

/// A scene of three items and one more, and the call's array: `count` of the
/// three, in one of their orders.
fn three(order: [usize; 3], count: usize) -> (Model, Vec<u32>, u32) {
    let m = Model::new();
    let items = [m.push(SCENE, 10), m.push(SCENE, 20), m.push(SCENE, 30)];
    let last = m.push(SCENE, 40);
    for item in items {
        m.set(item, |i| {
            i.active = true;
            i.refs = 1;
        });
        m.children.borrow_mut()[SCENE as usize].push(item);
    }
    let array = order.iter().take(count).map(|&i| items[i]).collect();
    (m, array, last)
}

const ORDERS: [[usize; 3]; 6] = [
    [0, 1, 2],
    [0, 2, 1],
    [1, 0, 2],
    [1, 2, 0],
    [2, 0, 1],
    [2, 1, 0],
];

/// #7925: handlers and sources that the call runs can walk the scenes. At each
/// of those points no group holds itself, and each item is in one list.
#[test]
fn no_group_is_ever_in_itself() {
    for order in ORDERS {
        for count in 1..=3 {
            let (m, array, _) = three(order, count);
            m.call(Some(SCENE), &array, count).unwrap();
            assert_eq!(*m.violations.borrow(), [""; 0], "{array:?}");
        }
    }
}

/// #7925: a handler takes an item out while the items are still in the scene:
/// NULL, no group, no signal, and the others are not changed.
#[test]
fn an_item_that_a_handler_took_answers_null() {
    for at in 0..3 {
        for taken in 0..3 {
            for away in [false, true] {
                let (m, array, last) = three([0, 1, 2], 3);
                let item = array[taken];
                let act = if away {
                    Act::MoveAway(item)
                } else {
                    Act::Remove(item)
                };
                m.hook.set(Some((At::InScene(array[at]), act)));

                assert_eq!(m.call(Some(SCENE), &array, 3), None);

                let mut left = array.clone();
                left.remove(taken);
                left.push(last);
                assert_eq!(m.list(SCENE), left);
                assert_eq!(m.list(OTHER), if away { vec![item] } else { vec![] });
                assert!(m.list(GROUP_SCENE).is_empty());
                for (index, &item) in array.iter().enumerate() {
                    assert_eq!(m.item(item).pos, 10 * (index as i32 + 1));
                    let held = i32::from(away || index != taken);
                    assert_eq!(m.item(item).refs, held);
                }
                assert!(m.signals.borrow().is_empty());
                assert_eq!(*m.violations.borrow(), [""; 0]);
                assert_eq!(m.locks(), [0, 0]);
            }
        }
    }
}

/// #7925: the same for the group itself.
#[test]
fn a_group_that_a_handler_removed_answers_null() {
    let (m, array, last) = three([0, 1, 2], 3);
    let group = last + 1;
    m.hook
        .set(Some((At::InScene(array[1]), Act::Remove(group))));

    assert_eq!(m.call(Some(SCENE), &array, 3), None);

    assert_eq!(m.list(SCENE), [array[0], array[1], array[2], last]);
    assert_eq!(m.item(group).refs, 0);
    assert!(m.signals.borrow().is_empty());
    assert_eq!(*m.violations.borrow(), [""; 0]);
    assert_eq!(m.locks(), [0, 0]);
}

/// #7925: a handler puts an item into the new group, changes the order or
/// moves the group: the call goes on, and the items stay where they are drawn.
#[test]
fn other_changes_by_a_handler_are_fine() {
    let (_, _, last) = three([0, 1, 2], 3);
    let group = last + 1;
    for (act, first, inner) in [
        (Act::Join(last), vec![group], vec![1, 2, 3, last]),
        (Act::ToFront(3), vec![group, last], vec![1, 2, 3]),
        (Act::Place(group, 7), vec![group, last], vec![1, 2, 3]),
    ] {
        let (m, array, _) = three([0, 1, 2], 3);
        m.hook.set(Some((At::InScene(array[1]), act)));

        assert_eq!(m.call(Some(SCENE), &array, 3), Some(group));

        assert_eq!(m.list(SCENE), first, "{act:?}");
        assert_eq!(m.list(GROUP_SCENE), inner, "{act:?}");
        for (index, &item) in array.iter().enumerate() {
            assert_eq!(m.on_screen(item), 10 * (index as i32 + 1), "{act:?}");
        }
        assert_eq!(*m.violations.borrow(), [""; 0], "{act:?}");
        assert_eq!(m.signals.borrow().len(), 1);
    }
}

/// #7925: a handler removes an item that is in the group already. Its source
/// is no longer an active child of either scene, and it is left alone.
#[test]
fn an_item_removed_from_the_new_group_is_not_active() {
    for at in 0..3 {
        for removed in 0..3 {
            let (m, array, last) = three([0, 1, 2], 3);
            let item = array[removed];
            m.hook
                .set(Some((At::InGroup(array[at]), Act::Remove(item))));

            let group = m.call(Some(SCENE), &array, 3);

            assert_eq!(group, Some(last + 1));
            let mut left = array.clone();
            left.remove(removed);
            assert_eq!(m.list(GROUP_SCENE), left);
            assert_eq!(m.children.borrow()[GROUP_SCENE as usize], left);
            assert!(m.children.borrow()[SCENE as usize].is_empty());
            assert_eq!(m.item(item).refs, 0);
            assert_eq!(*m.violations.borrow(), [""; 0]);
        }
    }
}

/// #7925: a handler removes the group when the items are in it: NULL and no
/// "item_add", as the group is gone.
#[test]
fn a_group_removed_with_its_items_answers_null() {
    let (m, array, last) = three([0, 1, 2], 3);
    let group = last + 1;
    m.hook
        .set(Some((At::InGroup(array[0]), Act::Remove(group))));

    assert_eq!(m.call(Some(SCENE), &array, 3), None);

    assert_eq!(m.list(SCENE), [last]);
    assert_eq!(m.item(group).refs, 0);
    assert!(m.signals.borrow().is_empty());
    assert_eq!(m.locks(), [0, 0]);
}

/// #7925: a handler of "item_add" removes the group: NULL, as nothing holds
/// the group for the caller.
#[test]
fn a_group_removed_when_it_is_added_answers_null() {
    let (m, array, last) = three([0, 1, 2], 3);
    let group = last + 1;
    m.hook.set(Some((At::Added, Act::Remove(group))));

    assert_eq!(m.call(Some(SCENE), &array, 3), None);

    assert_eq!(m.list(SCENE), [last]);
    assert_eq!(m.item(group).refs, 0);
    assert_eq!(m.signals.borrow().len(), 1);
    assert_eq!(*m.violations.borrow(), [""; 0]);
    assert_eq!(m.locks(), [0, 0]);
}

/// #7925: an item that is in the array twice: NULL, before anything is
/// created.
#[test]
fn an_item_given_twice_answers_null() {
    for order in [&[1, 1][..], &[0, 0, 1], &[0, 1, 0], &[1, 0, 0], &[1, 2, 1]] {
        let (m, items, last) = three([0, 1, 2], 3);
        let array: Vec<u32> = order.iter().map(|&i| items[i]).collect();

        assert_eq!(m.call(Some(SCENE), &array, array.len()), None, "{order:?}");

        assert_eq!(m.list(SCENE), [items[0], items[1], items[2], last]);
        assert_eq!(m.scene_count(), 3);
        assert_eq!(m.canvas_refs.get(), 0);
        for item in items {
            assert_eq!(m.item(item).refs, 1);
        }
        assert!(m.signals.borrow().is_empty());
        assert_eq!(m.locks(), [0, 0]);
    }
}
