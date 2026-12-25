//! Tier 1 mirrors test_sceneitem_group_add_remove.c through the safe core.
//! The model is a scene, a group's own scene, another scene and a second
//! group's scene (their item lists, active children and lock depths), items
//! (group flag, parent, a transform offset, whether they contain the group,
//! whether they are active), the recursion warning and the `"refresh"`
//! signal; the real scenes, transforms, locks and signals stay Tier 2 and
//! Tier 3.
use obs_scene::item_group_add_remove::{GroupMove, add_item, remove_item};
use std::cell::{Cell, RefCell};

/// Model ids: 0 is NULL.
const NULL: u32 = 0;
const SCENE: u32 = 1;
const GROUP_SCENE: u32 = 2;
const OTHER: u32 = 3;
const SECOND_GROUP_SCENE: u32 = 4;
const SCENES: usize = 5;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Call {
    IsGroup(u32),
    Parent(u32),
    GroupScene(u32),
    WouldRecurse(u32, u32),
    WarnRecurse(u32, u32),
    Lock(u32),
    Unlock(u32),
    RemoveGroupTransform(u32, u32),
    Detach(u32),
    Attach(u32, u32),
    MoveActiveChild(u32, u32, u32),
    ApplyGroupTransform(u32, u32),
    ResizeGroup(u32),
    SignalRefresh(u32),
}

#[derive(Clone, Debug, Default)]
struct Item {
    is_group: bool,
    parent: u32,
    /// The item's position: in its scene, or counted from its group.
    pos: i32,
    /// For a group item: its own scene.
    group_scene: u32,
    /// The item contains the group (`move_would_recurse()`).
    contains_group: bool,
    /// The item has an active reference.
    active: bool,
    /// How often the group was resized.
    resized: u32,
}

/// What a `"refresh"` saw: its scene, the scene's list and group's list
/// then, and the lock depths of the scene and the group's scene.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Seen {
    scene: u32,
    listed: Vec<u32>,
    group_listed: Vec<u32>,
    locks: [u32; 2],
}

#[derive(Debug, Default)]
struct Model {
    /// Index 0 is the NULL item, never used.
    items: RefCell<Vec<Item>>,
    lists: RefCell<[Vec<u32>; SCENES]>,
    /// Each scene's active children (`obs_source_add_active_child()`).
    children: RefCell<[Vec<u32>; SCENES]>,
    depth: RefCell<[u32; SCENES]>,
    calls: RefCell<Vec<(Call, [u32; 2])>>,
    /// The item that leaves its scene while the first lock is waited for.
    leaves: Cell<Option<u32>>,
    /// The item another thread moves to that scene (or out of every scene)
    /// right after its parent was read for the first time.
    moves_after_read: Cell<Option<(u32, u32)>>,
    signals: RefCell<Vec<Seen>>,
    warnings: RefCell<Vec<(u32, u32)>>,
}

/// SCENE holds `a`, a group of `count` items, then `b`; the group is offset
/// by 40. Another scene holds `elsewhere`, and SCENE also holds a second
/// group with `in_second`.
struct Fixture {
    model: Model,
    a: u32,
    group: u32,
    b: u32,
    second: u32,
    in_second: u32,
    elsewhere: u32,
    inner: Vec<u32>,
}

impl Fixture {
    fn new(count: u32) -> Self {
        let model = Model::default();
        model.items.borrow_mut().push(Item::default());
        let a = model.new_item(SCENE, 0);
        let group = model.new_item(SCENE, 40);
        let b = model.new_item(SCENE, 200);
        let second = model.new_item(SCENE, 0);
        {
            let mut items = model.items.borrow_mut();
            items[group as usize].is_group = true;
            items[group as usize].group_scene = GROUP_SCENE;
            items[second as usize].is_group = true;
            items[second as usize].group_scene = SECOND_GROUP_SCENE;
        }
        let inner: Vec<u32> = (0..count)
            .map(|i| model.new_item(GROUP_SCENE, 5 * i32::try_from(i).unwrap()))
            .collect();
        let in_second = model.new_item(SECOND_GROUP_SCENE, 0);
        let elsewhere = model.new_item(OTHER, 0);
        {
            let mut lists = model.lists.borrow_mut();
            lists[SCENE as usize] = vec![a, group, b, second];
            lists[GROUP_SCENE as usize].clone_from(&inner);
            lists[SECOND_GROUP_SCENE as usize] = vec![in_second];
            lists[OTHER as usize] = vec![elsewhere];
        }
        Self {
            model,
            a,
            group,
            b,
            second,
            in_second,
            elsewhere,
            inner,
        }
    }

    /// Every list, for "nothing changed".
    fn lists(&self) -> [Vec<u32>; SCENES] {
        self.model.lists.borrow().clone()
    }
}

impl Model {
    fn new_item(&self, parent: u32, pos: i32) -> u32 {
        let mut items = self.items.borrow_mut();
        items.push(Item {
            parent,
            pos,
            ..Item::default()
        });
        u32::try_from(items.len() - 1).unwrap()
    }

    fn item(&self, id: u32) -> Item {
        self.items.borrow()[id as usize].clone()
    }

    fn set(&self, id: u32, f: impl FnOnce(&mut Item)) {
        f(&mut self.items.borrow_mut()[id as usize]);
    }

    fn list(&self, scene: u32) -> Vec<u32> {
        self.lists.borrow()[scene as usize].clone()
    }

    fn locks(&self) -> [u32; 2] {
        let depth = self.depth.borrow();
        [depth[SCENE as usize], depth[GROUP_SCENE as usize]]
    }

    /// One read of the item's parent.
    fn read_parent(&self, item: u32) -> u32 {
        let parent = self.item(item).parent;
        if let Some((moved, to)) = self
            .moves_after_read
            .get()
            .filter(|&(moved, _)| moved == item)
        {
            self.moves_after_read.set(None);
            self.lists.borrow_mut()[parent as usize].retain(|&i| i != moved);
            if to != NULL {
                self.lists.borrow_mut()[to as usize].push(moved);
            }
            self.set(moved, |item| item.parent = to);
        }
        parent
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

    fn offset(&self, group: u32) -> i32 {
        self.item(group).pos
    }
}

impl GroupMove for Model {
    type Item = u32;
    type Scene = u32;

    fn is_group(&self, item: u32) -> bool {
        self.log(Call::IsGroup(item));
        self.item(item).is_group
    }

    fn exists(&self, scene: u32) -> bool {
        scene != NULL
    }

    fn parent(&self, item: u32) -> u32 {
        self.log(Call::Parent(item));
        self.read_parent(item)
    }

    fn group_scene(&self, group: u32) -> u32 {
        self.log(Call::GroupScene(group));
        self.item(group).group_scene
    }

    fn would_recurse(&self, to: u32, item: u32) -> bool {
        self.log(Call::WouldRecurse(to, item));
        self.item(item).contains_group
    }

    fn warn_recurse(&self, item: u32, group: u32) {
        self.log(Call::WarnRecurse(item, group));
        self.warnings.borrow_mut().push((item, group));
    }

    fn lock(&self, scene: u32) {
        self.log(Call::Lock(scene));
        assert_ne!(scene, NULL, "locked a NULL scene");
        if let Some(item) = self.leaves.take() {
            let parent = self.item(item).parent;
            self.lists.borrow_mut()[parent as usize].retain(|&i| i != item);
            self.set(item, |item| item.parent = NULL);
        }
        self.depth.borrow_mut()[scene as usize] += 1;
    }

    fn unlock(&self, scene: u32) {
        self.log(Call::Unlock(scene));
        let mut depth = self.depth.borrow_mut();
        assert!(depth[scene as usize] > 0, "unlocked before it was locked");
        depth[scene as usize] -= 1;
    }

    fn remove_group_transform(&self, group: u32, item: u32) {
        self.log(Call::RemoveGroupTransform(group, item));
        // remove_group_transform() does nothing for an item with no parent,
        // and otherwise counts its transform from the group, wherever it is.
        if self.item(item).parent == NULL {
            return;
        }
        let offset = self.offset(group);
        self.set(item, |item| item.pos += offset);
    }

    fn detach(&self, item: u32) {
        self.log(Call::Detach(item));
        let parent = self.item(item).parent;
        self.lists.borrow_mut()[parent as usize].retain(|&i| i != item);
        self.set(item, |item| item.parent = NULL);
    }

    fn attach(&self, scene: u32, item: u32) {
        self.log(Call::Attach(scene, item));
        self.lists.borrow_mut()[scene as usize].insert(0, item);
        self.set(item, |item| item.parent = scene);
    }

    fn move_active_child(&self, from: u32, to: u32, item: u32) {
        self.log(Call::MoveActiveChild(from, to, item));
        if from == to || !self.item(item).active {
            return;
        }
        let mut children = self.children.borrow_mut();
        children[to as usize].push(item);
        children[from as usize].retain(|&i| i != item);
    }

    fn apply_group_transform(&self, item: u32, group: u32) {
        self.log(Call::ApplyGroupTransform(item, group));
        let offset = self.offset(group);
        self.set(item, |item| item.pos -= offset);
    }

    fn resize_group(&self, group: u32) {
        self.log(Call::ResizeGroup(group));
        self.set(group, |group| group.resized += 1);
    }

    fn signal_refresh(&self, scene: u32) {
        self.log(Call::SignalRefresh(scene));
        let seen = Seen {
            scene,
            listed: self.list(scene),
            group_listed: self.list(GROUP_SCENE),
            locks: self.locks(),
        };
        self.signals.borrow_mut().push(seen);
    }
}

/// A NULL group or item, or a group item that is not a group: only the
/// checks before it, in the original's order.
#[test]
fn null_and_plain_items() {
    let f = Fixture::new(2);
    let m = &f.model;
    let before = f.lists();
    let g1 = f.inner[0];

    add_item(m, None, Some(f.b));
    add_item(m, None, None);
    assert!(m.calls().is_empty());
    add_item(m, Some(f.a), Some(f.b));
    add_item(m, Some(f.a), None);
    assert_eq!(m.calls(), [Call::IsGroup(f.a), Call::IsGroup(f.a)]);
    m.clear();
    add_item(m, Some(f.group), None);
    assert_eq!(m.calls(), [Call::IsGroup(f.group)]);
    m.clear();

    remove_item(m, Some(f.group), None);
    remove_item(m, None, None);
    remove_item(m, None, Some(g1));
    assert!(m.calls().is_empty());
    remove_item(m, Some(f.a), Some(g1));
    assert_eq!(m.calls(), [Call::IsGroup(f.a)]);

    assert_eq!(f.lists(), before);
    assert!(m.signals.borrow().is_empty());
    assert!(m.warnings.borrow().is_empty());
}

/// An item in another scene, already in the group, or in another group is
/// not added: the parent check reads the item's parent once, after the
/// group's parent and own scene.
#[test]
fn add_refuses_items_outside_the_scene() {
    let f = Fixture::new(2);
    let m = &f.model;
    let before = f.lists();

    for item in [f.elsewhere, f.inner[0], f.in_second] {
        m.clear();
        add_item(m, Some(f.group), Some(item));
        assert_eq!(
            m.calls(),
            [
                Call::IsGroup(f.group),
                Call::Parent(f.group),
                Call::GroupScene(f.group),
                Call::Parent(item),
            ]
        );
    }

    assert_eq!(f.lists(), before);
    assert!(m.signals.borrow().is_empty());
    assert!(m.warnings.borrow().is_empty());
}

/// An item that contains the group: one warning naming the item and the
/// group, then nothing.
#[test]
fn add_refuses_recursion_with_a_warning() {
    let f = Fixture::new(2);
    let m = &f.model;
    let before = f.lists();
    m.set(f.b, |item| item.contains_group = true);

    add_item(m, Some(f.group), Some(f.b));

    assert_eq!(
        m.calls(),
        [
            Call::IsGroup(f.group),
            Call::Parent(f.group),
            Call::GroupScene(f.group),
            Call::Parent(f.b),
            Call::WouldRecurse(GROUP_SCENE, f.b),
            Call::WarnRecurse(f.b, f.group),
        ]
    );
    assert_eq!(*m.warnings.borrow(), [(f.b, f.group)]);
    assert_eq!(f.lists(), before);
    assert_eq!(m.item(f.b).pos, 200);
    assert!(m.signals.borrow().is_empty());
    assert_eq!(m.locks(), [0, 0]);
}

/// An added item goes first in the group's list with its transform values
/// (taken out of and back into the group's frame), the group resizes, and
/// one "refresh" fires on the scene after both locks are free.
#[test]
fn add_moves_the_item_into_the_group() {
    let f = Fixture::new(2);
    let m = &f.model;
    m.set(f.b, |item| item.active = true);
    m.children.borrow_mut()[SCENE as usize].push(f.b);

    add_item(m, Some(f.group), Some(f.b));

    assert_eq!(m.list(SCENE), [f.a, f.group, f.second]);
    assert_eq!(m.list(GROUP_SCENE), [f.b, f.inner[0], f.inner[1]]);
    assert_eq!(m.item(f.b).parent, GROUP_SCENE);
    assert_eq!(m.item(f.b).pos, 200);
    assert_eq!(m.item(f.group).resized, 1);
    assert_eq!(m.children.borrow()[GROUP_SCENE as usize], [f.b]);
    assert!(m.children.borrow()[SCENE as usize].is_empty());
    assert_eq!(
        *m.signals.borrow(),
        [Seen {
            scene: SCENE,
            listed: vec![f.a, f.group, f.second],
            group_listed: vec![f.b, f.inner[0], f.inner[1]],
            locks: [0, 0],
        }]
    );
    assert!(m.warnings.borrow().is_empty());
}

/// The original's calls in order, each with the lock depths of the scene and
/// the group's scene when it starts.
#[test]
fn add_call_order_and_locks() {
    let f = Fixture::new(1);
    let m = &f.model;
    let (g, b) = (f.group, f.b);

    add_item(m, Some(g), Some(b));

    assert_eq!(
        *m.calls.borrow(),
        [
            (Call::IsGroup(g), [0, 0]),
            (Call::Parent(g), [0, 0]),
            (Call::GroupScene(g), [0, 0]),
            (Call::Parent(b), [0, 0]),
            (Call::WouldRecurse(GROUP_SCENE, b), [0, 0]),
            (Call::Lock(SCENE), [0, 0]),
            (Call::Lock(GROUP_SCENE), [1, 0]),
            (Call::Parent(g), [1, 1]),
            (Call::Parent(b), [1, 1]),
            (Call::RemoveGroupTransform(g, b), [1, 1]),
            (Call::Detach(b), [1, 1]),
            (Call::Attach(GROUP_SCENE, b), [1, 1]),
            (Call::MoveActiveChild(SCENE, GROUP_SCENE, b), [1, 1]),
            (Call::ApplyGroupTransform(b, g), [1, 1]),
            (Call::ResizeGroup(g), [1, 1]),
            (Call::Unlock(GROUP_SCENE), [1, 1]),
            (Call::Unlock(SCENE), [1, 0]),
            (Call::SignalRefresh(SCENE), [0, 0]),
        ]
    );
}

/// A removed item goes first in the scene's list, its transform taken out of
/// the group's frame; the rest of the group stays; the group resizes; one
/// "refresh" on the scene.
#[test]
fn remove_moves_the_item_out_of_the_group() {
    let f = Fixture::new(3);
    let m = &f.model;
    let g2 = f.inner[1];
    m.set(g2, |item| item.active = true);
    m.children.borrow_mut()[GROUP_SCENE as usize].push(g2);

    remove_item(m, Some(f.group), Some(g2));

    assert_eq!(m.list(SCENE), [g2, f.a, f.group, f.b, f.second]);
    assert_eq!(m.list(GROUP_SCENE), [f.inner[0], f.inner[2]]);
    assert_eq!(m.item(g2).parent, SCENE);
    assert_eq!(m.item(g2).pos, 5 + 40);
    assert_eq!(m.item(f.inner[0]).pos, 0);
    assert_eq!(m.item(f.inner[2]).pos, 10);
    assert_eq!(m.item(f.group).resized, 1);
    assert_eq!(m.children.borrow()[SCENE as usize], [g2]);
    assert!(m.children.borrow()[GROUP_SCENE as usize].is_empty());
    assert_eq!(
        *m.signals.borrow(),
        [Seen {
            scene: SCENE,
            listed: vec![g2, f.a, f.group, f.b, f.second],
            group_listed: vec![f.inner[0], f.inner[2]],
            locks: [0, 0],
        }]
    );
}

/// The group's last item out leaves an empty group.
#[test]
fn remove_last_item() {
    let f = Fixture::new(1);
    let m = &f.model;
    let g1 = f.inner[0];

    remove_item(m, Some(f.group), Some(g1));

    assert_eq!(m.list(SCENE), [g1, f.a, f.group, f.b, f.second]);
    assert!(m.list(GROUP_SCENE).is_empty());
    assert_eq!(m.item(f.group).resized, 1);
    assert_eq!(m.signals.borrow().len(), 1);
}

/// The original's calls in order: the item's parent is read before the
/// group's; no group transform comes back. The C reads the item's parent once
/// more for the check, an intentional difference (#7738).
#[test]
fn remove_call_order_and_locks() {
    let f = Fixture::new(1);
    let m = &f.model;
    let (g, g1) = (f.group, f.inner[0]);

    remove_item(m, Some(g), Some(g1));

    assert_eq!(
        *m.calls.borrow(),
        [
            (Call::IsGroup(g), [0, 0]),
            (Call::Parent(g1), [0, 0]),
            (Call::Parent(g), [0, 0]),
            (Call::GroupScene(g), [0, 0]),
            (Call::Lock(SCENE), [0, 0]),
            (Call::Lock(GROUP_SCENE), [1, 0]),
            (Call::Parent(g), [1, 1]),
            (Call::Parent(g1), [1, 1]),
            (Call::RemoveGroupTransform(g, g1), [1, 1]),
            (Call::Detach(g1), [1, 1]),
            (Call::Attach(SCENE, g1), [1, 1]),
            (Call::MoveActiveChild(GROUP_SCENE, SCENE, g1), [1, 1]),
            (Call::ResizeGroup(g), [1, 1]),
            (Call::Unlock(GROUP_SCENE), [1, 1]),
            (Call::Unlock(SCENE), [1, 0]),
            (Call::SignalRefresh(SCENE), [0, 0]),
        ]
    );
}

/// An item that is not in the group (in the scene, another group or another
/// scene) is left alone: the item check of obs-scene-item-order.c.h (the C
/// moved it anyway, the intentional difference listed there).
#[test]
fn remove_refuses_items_outside_the_group() {
    let f = Fixture::new(2);
    let m = &f.model;
    let before = f.lists();

    for item in [f.b, f.in_second, f.elsewhere] {
        m.clear();
        remove_item(m, Some(f.group), Some(item));
        assert_eq!(
            m.calls(),
            [
                Call::IsGroup(f.group),
                Call::Parent(item),
                Call::Parent(f.group),
                Call::GroupScene(f.group),
            ]
        );
    }

    assert_eq!(f.lists(), before);
    assert!(m.signals.borrow().is_empty());
}

/// Out and back in: the item ends first in the group with its values taken
/// out of the group's frame (as in C, its place moves by the group's offset).
#[test]
fn remove_then_add() {
    let f = Fixture::new(2);
    let m = &f.model;
    let g2 = f.inner[1];

    remove_item(m, Some(f.group), Some(g2));
    add_item(m, Some(f.group), Some(g2));

    assert_eq!(m.list(SCENE), [f.a, f.group, f.b, f.second]);
    assert_eq!(m.list(GROUP_SCENE), [g2, f.inner[0]]);
    assert_eq!(m.item(g2).pos, 5 + 40);
    assert_eq!(m.item(f.group).resized, 2);
    assert_eq!(m.signals.borrow().len(), 2);
    assert_eq!(m.locks(), [0, 0]);
}

/// An inactive item's move still asks move_active_child(), which leaves the
/// links alone.
#[test]
fn inactive_item_keeps_no_link() {
    let f = Fixture::new(1);
    let m = &f.model;

    add_item(m, Some(f.group), Some(f.b));

    assert!(
        m.calls()
            .contains(&Call::MoveActiveChild(SCENE, GROUP_SCENE, f.b))
    );
    assert!(m.children.borrow().iter().all(Vec::is_empty));
}

/// #7738: the item or the group left its scene before the locks were free.
/// Nothing moves, and nothing is signalled.
#[test]
fn an_item_or_group_that_left_while_waiting_is_left_alone() {
    for group_leaves in [false, true] {
        for add in [false, true] {
            let f = Fixture::new(2);
            let m = &f.model;
            let item = if add { f.b } else { f.inner[0] };
            let gone = if group_leaves { f.group } else { item };
            m.leaves.set(Some(gone));
            let mut left = f.lists();
            for list in &mut left {
                list.retain(|&i| i != gone);
            }

            if add {
                add_item(m, Some(f.group), Some(item));
            } else {
                remove_item(m, Some(f.group), Some(item));
            }

            assert_eq!(f.lists(), left);
            assert_eq!(m.item(gone).parent, NULL);
            assert!(m.signals.borrow().is_empty());
            assert_eq!(m.locks(), [0, 0]);
        }
    }
}

/// A group in no scene is left alone.
#[test]
fn a_group_in_no_scene_is_left_alone() {
    let f = Fixture::new(2);
    let m = &f.model;
    m.set(f.group, |item| item.parent = NULL);
    m.set(f.b, |item| item.parent = NULL);
    let before = f.lists();

    add_item(m, Some(f.group), Some(f.b));
    remove_item(m, Some(f.group), Some(f.inner[0]));

    assert_eq!(f.lists(), before);
    assert_eq!(
        m.calls(),
        [
            Call::IsGroup(f.group),
            Call::Parent(f.group),
            Call::IsGroup(f.group),
            Call::Parent(f.inner[0]),
            Call::Parent(f.group),
        ]
    );
}

/// #7738: the group left its scene right after the first look at its parent.
/// No NULL scene is locked, nothing moves, and nothing is signalled.
#[test]
fn a_group_that_left_after_the_first_look_is_left_alone() {
    for add in [false, true] {
        let f = Fixture::new(2);
        let m = &f.model;
        let item = if add { f.b } else { f.inner[0] };
        m.moves_after_read.set(Some((f.group, NULL)));
        let mut left = f.lists();
        left[SCENE as usize].retain(|&i| i != f.group);

        if add {
            add_item(m, Some(f.group), Some(item));
        } else {
            remove_item(m, Some(f.group), Some(item));
        }

        assert_eq!(f.lists(), left);
        assert!(m.signals.borrow().is_empty());
        assert_eq!(m.locks(), [0, 0]);
    }
}

/// #7738: an item in no scene at the first look came back to the group right
/// after it. The scene that was read first is the one that counts.
#[test]
fn an_item_that_came_back_after_the_first_look_is_left_alone() {
    let f = Fixture::new(2);
    let m = &f.model;
    let item = f.inner[1];
    m.lists.borrow_mut()[GROUP_SCENE as usize].retain(|&i| i != item);
    m.set(item, |item| item.parent = NULL);
    m.moves_after_read.set(Some((item, GROUP_SCENE)));
    let there = f.lists().map(|mut list| {
        if list == [f.inner[0]] {
            list.push(item);
        }
        list
    });

    remove_item(m, Some(f.group), Some(item));

    assert_eq!(f.lists(), there);
    assert!(m.signals.borrow().is_empty());
    assert_eq!(m.locks(), [0, 0]);
}
