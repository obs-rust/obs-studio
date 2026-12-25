//! Tier 1 mirrors test_sceneitem_group_ungroup.c through the safe core. The
//! model is a scene and a group's own scene (their item lists and the lock
//! depth of each), items (group flag, parent, source, a transform offset,
//! visibility, lock and references), and the `"item_remove"` and `"refresh"`
//! signals; the real scenes, transforms, locks and signals stay Tier 2 and
//! Tier 3.
use obs_scene::item_ungroup::{Ungroup, ungroup, ungroup2};
use std::cell::{Cell, RefCell};

/// Model ids: 0 is NULL.
const NULL: u32 = 0;
const SCENE: u32 = 1;
const GROUP_SCENE: u32 = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Call {
    IsGroup(u32),
    Parent(u32),
    GroupScene(u32),
    SignalItemRemove(u32, u32),
    Lock(u32),
    Unlock(u32),
    FirstItem(u32),
    Next(u32),
    Source(u32),
    RemoveGroupTransform(u32, u32),
    AddInternal(u32, u32, u32),
    DuplicateItemData(u32, u32),
    ApplyGroupTransform(u32, u32),
    Detach(u32),
    Addref(u32),
    Release(u32),
    SignalRefresh(u32),
}

#[derive(Clone, Debug, Default)]
struct Item {
    is_group: bool,
    parent: u32,
    source: u32,
    /// The item's position: in its scene, or relative to its group.
    pos: i32,
    visible: bool,
    locked: bool,
    refs: u32,
    /// For a group item: its own scene and its offset in the scene.
    group_scene: u32,
}

/// What a signal saw: its kind, scene and item, the scene's list then and
/// the lock depths of the scene and the group's scene.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Seen {
    refresh: bool,
    scene: u32,
    item: u32,
    listed: Vec<u32>,
    locks: [u32; 2],
}

#[derive(Debug, Default)]
struct Model {
    /// Index 0 is the NULL item, never used.
    items: RefCell<Vec<Item>>,
    /// Lists of SCENE and GROUP_SCENE (index 0 unused).
    lists: RefCell<[Vec<u32>; 3]>,
    depth: RefCell<[u32; 3]>,
    calls: RefCell<Vec<(Call, [u32; 2])>>,
    signals: RefCell<Vec<Seen>>,
    /// The sources `add_internal()` refuses (returns NULL for).
    refused: Vec<u32>,
    /// The sources whose new item is removed before its add returns.
    removed_in_add: Vec<u32>,
    /// The same, for the copies.
    removed_in_copy: Vec<u32>,
    /// Removed, once, in the first add.
    lost_in_add: Cell<Option<u32>>,
    /// The group leaves its scene while the scene's lock is waited for.
    group_leaves: Cell<Option<u32>>,
    /// The item that another thread takes out of its scene right after its
    /// parent was read for the first time.
    leaves_after_read: Cell<Option<u32>>,
}

impl Model {
    /// SCENE holds `a`, then a group of `count` items, then `b`. Returns
    /// (a, group, b, the group's items).
    fn with_group(count: u32) -> (Self, u32, u32, u32, Vec<u32>) {
        let model = Self::default();
        model.items.borrow_mut().push(Item::default());
        let a = model.new_item(SCENE, 100, 0);
        let group = model.new_item(SCENE, 200, 40);
        {
            let mut items = model.items.borrow_mut();
            let g = &mut items[group as usize];
            g.is_group = true;
            g.group_scene = GROUP_SCENE;
        }
        let b = model.new_item(SCENE, 300, 0);
        let inner: Vec<u32> = (0..count)
            .map(|i| {
                let i = i32::try_from(i).unwrap();
                model.new_item(GROUP_SCENE, u32::try_from(1000 + i).unwrap(), 5 * i)
            })
            .collect();
        model.lists.borrow_mut()[SCENE as usize] = vec![a, group, b];
        model.lists.borrow_mut()[GROUP_SCENE as usize].clone_from(&inner);
        (model, a, group, b, inner)
    }

    fn new_item(&self, parent: u32, source: u32, pos: i32) -> u32 {
        let mut items = self.items.borrow_mut();
        items.push(Item {
            parent,
            source,
            pos,
            visible: true,
            refs: 1,
            ..Item::default()
        });
        u32::try_from(items.len() - 1).unwrap()
    }

    fn item(&self, id: u32) -> Item {
        self.items.borrow()[id as usize].clone()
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
        if self.leaves_after_read.get() == Some(item) {
            self.leaves_after_read.set(None);
            self.lists.borrow_mut()[parent as usize].retain(|&i| i != item);
            self.items.borrow_mut()[item as usize].parent = NULL;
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

    fn signals(&self) -> Vec<Seen> {
        self.signals.borrow().clone()
    }

    fn see(&self, refresh: bool, scene: u32, item: u32) {
        let seen = Seen {
            refresh,
            scene,
            item,
            listed: self.list(scene),
            locks: self.locks(),
        };
        self.signals.borrow_mut().push(seen);
    }

    /// What a handler's `obs_sceneitem_remove()` does.
    fn remove(&self, item: u32) {
        let scene = self.item(item).parent;
        self.lists.borrow_mut()[scene as usize].retain(|&i| i != item);
        let mut items = self.items.borrow_mut();
        items[item as usize].parent = NULL;
        items[item as usize].refs -= 1;
    }

    /// What a use after the last release would be.
    fn assert_alive(&self, item: u32) {
        assert!(self.item(item).refs > 0, "item {item} was freed");
    }

    /// The offset of the group item `group` in its scene.
    fn offset(&self, group: u32) -> i32 {
        self.item(group).pos
    }
}

impl Ungroup for Model {
    type Item = u32;
    type Scene = u32;
    type Source = u32;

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

    fn group_scene(&self, item: u32) -> u32 {
        self.log(Call::GroupScene(item));
        self.item(item).group_scene
    }

    fn signal_item_remove(&self, scene: u32, item: u32) {
        self.log(Call::SignalItemRemove(scene, item));
        self.see(false, scene, item);
    }

    fn lock(&self, scene: u32) {
        self.log(Call::Lock(scene));
        assert_ne!(scene, NULL, "locked a NULL scene");
        if let Some(group) = self.group_leaves.take() {
            self.lists.borrow_mut()[scene as usize].retain(|&i| i != group);
            self.items.borrow_mut()[group as usize].parent = NULL;
        }
        self.depth.borrow_mut()[scene as usize] += 1;
    }

    fn unlock(&self, scene: u32) {
        self.log(Call::Unlock(scene));
        let mut depth = self.depth.borrow_mut();
        assert!(depth[scene as usize] > 0, "unlocked before it was locked");
        depth[scene as usize] -= 1;
    }

    fn first_item(&self, scene: u32) -> Option<u32> {
        self.log(Call::FirstItem(scene));
        self.list(scene).first().copied()
    }

    fn next(&self, item: u32) -> Option<u32> {
        self.log(Call::Next(item));
        self.assert_alive(item);
        let list = self.list(self.item(item).parent);
        let index = list.iter().position(|&i| i == item).unwrap();
        list.get(index + 1).copied()
    }

    fn source(&self, item: u32) -> u32 {
        self.log(Call::Source(item));
        self.item(item).source
    }

    fn remove_group_transform(&self, group: u32, item: u32) {
        self.log(Call::RemoveGroupTransform(group, item));
        let offset = self.offset(group);
        self.items.borrow_mut()[item as usize].pos += offset;
    }

    fn add_internal(&self, scene: u32, source: u32, insert_after: u32) -> Option<u32> {
        self.log(Call::AddInternal(scene, source, insert_after));
        self.assert_alive(insert_after);
        if self.refused.contains(&source) {
            return None;
        }
        let item = self.new_item(scene, source, 0);
        // The scene's reference, and the caller's.
        self.items.borrow_mut()[item as usize].refs = 2;
        let mut lists = self.lists.borrow_mut();
        let list = &mut lists[scene as usize];
        match list.iter().position(|&i| i == insert_after) {
            Some(index) => list.insert(index + 1, item),
            None => list.push(item),
        }
        drop(lists);
        if self.removed_in_add.contains(&source) {
            self.remove(item);
        }
        if let Some(lost) = self.lost_in_add.take() {
            self.remove(lost);
        }
        Some(item)
    }

    fn duplicate_item_data(&self, dst: u32, src: u32) {
        self.log(Call::DuplicateItemData(dst, src));
        self.assert_alive(src);
        assert_eq!(
            self.item(dst).parent,
            SCENE,
            "a copy to an item in no scene"
        );
        let src = self.item(src);
        if self.removed_in_copy.contains(&src.source) {
            self.remove(dst);
        }
        let mut items = self.items.borrow_mut();
        let dst = &mut items[dst as usize];
        dst.pos = src.pos;
        dst.visible = src.visible;
        dst.locked = src.locked;
    }

    fn apply_group_transform(&self, item: u32, group: u32) {
        self.log(Call::ApplyGroupTransform(item, group));
        self.assert_alive(item);
        self.assert_alive(group);
        let offset = self.offset(group);
        self.items.borrow_mut()[item as usize].pos -= offset;
    }

    fn detach(&self, item: u32) {
        self.log(Call::Detach(item));
        self.assert_alive(item);
        let parent = self.item(item).parent;
        self.lists.borrow_mut()[parent as usize].retain(|&i| i != item);
        self.items.borrow_mut()[item as usize].parent = NULL;
    }

    fn addref(&self, item: u32) {
        self.log(Call::Addref(item));
        self.assert_alive(item);
        self.items.borrow_mut()[item as usize].refs += 1;
    }

    fn release(&self, item: u32) {
        self.log(Call::Release(item));
        let mut items = self.items.borrow_mut();
        items[item as usize].refs -= 1;
    }

    fn signal_refresh(&self, scene: u32) {
        self.log(Call::SignalRefresh(scene));
        self.see(true, scene, NULL);
    }
}

/// A plain item and a NULL item: nothing but the checks; through ungroup2 a
/// plain item still gets "refresh" when asked.
#[test]
fn null_and_plain_items() {
    let (model, a, _group, _b, _inner) = Model::with_group(1);
    let before = model.list(SCENE);

    ungroup(&model, a);
    assert_eq!(model.calls(), [Call::IsGroup(a)]);
    model.calls.borrow_mut().clear();

    ungroup2(&model, None, true);
    ungroup2(&model, None, false);
    assert!(model.calls().is_empty());

    ungroup2(&model, Some(a), false);
    assert_eq!(model.calls(), [Call::Parent(a), Call::IsGroup(a)]);
    model.calls.borrow_mut().clear();

    ungroup2(&model, Some(a), true);
    assert_eq!(
        model.calls(),
        [
            Call::Parent(a),
            Call::IsGroup(a),
            Call::SignalRefresh(SCENE)
        ]
    );
    assert_eq!(model.signals().len(), 1);
    assert!(model.signals()[0].refresh);
    assert_eq!(model.list(SCENE), before);
    assert_eq!(model.item(a).refs, 1);
}

/// The group's items come back in order where the group was, as new items
/// of the same sources with their scene transform, visibility and lock;
/// one "item_remove" before anything moves; the group detached and released.
#[test]
fn items_return_in_order() {
    let (model, a, group, b, inner) = Model::with_group(3);
    model.items.borrow_mut()[inner[1] as usize].visible = false;
    model.items.borrow_mut()[inner[2] as usize].locked = true;

    ungroup(&model, group);

    let list = model.list(SCENE);
    assert_eq!(list.len(), 5);
    assert_eq!(list[0], a);
    assert_eq!(list[4], b);
    for (i, &original) in inner.iter().enumerate() {
        let new = model.item(list[i + 1]);
        let old = model.item(original);
        assert!(!inner.contains(&list[i + 1]));
        assert_eq!(new.parent, SCENE);
        assert_eq!(new.source, old.source);
        assert_eq!(new.pos, old.pos + model.offset(group));
        assert_eq!(new.visible, old.visible);
        assert_eq!(new.locked, old.locked);
        assert_eq!(new.refs, 1);
        // The original is back in the group's coordinates, still there.
        assert_eq!(old.pos, 5 * i32::try_from(i).unwrap());
        assert_eq!(old.parent, GROUP_SCENE);
    }
    assert_eq!(model.list(GROUP_SCENE), inner);
    assert_eq!(model.item(group).parent, NULL);
    assert_eq!(model.item(group).refs, 0);
    assert_eq!(
        model.signals(),
        [Seen {
            refresh: false,
            scene: SCENE,
            item: group,
            listed: vec![a, group, b],
            locks: [0, 0],
        }]
    );
    assert_eq!(model.locks(), [0, 0]);
}

/// An empty group just goes.
#[test]
fn empty_group() {
    let (model, a, group, b, _inner) = Model::with_group(0);

    ungroup(&model, group);

    assert_eq!(model.list(SCENE), [a, b]);
    assert_eq!(
        model.calls(),
        [
            Call::IsGroup(group),
            Call::Parent(group),
            Call::GroupScene(group),
            Call::Addref(group),
            Call::SignalItemRemove(SCENE, group),
            Call::Lock(SCENE),
            Call::Parent(group),
            Call::Lock(GROUP_SCENE),
            Call::FirstItem(GROUP_SCENE),
            Call::Unlock(GROUP_SCENE),
            Call::Parent(group),
            Call::Detach(group),
            Call::Unlock(SCENE),
            Call::Release(group),
            Call::Release(group),
        ]
    );
    assert_eq!(model.item(group).refs, 0);
    assert_eq!(model.signals().len(), 1);
}

/// The original's calls in order, each with the lock depths of the scene and
/// the group's scene when it starts: the walk runs under both, the detach
/// under the scene's only, the signal and the release under none.
#[test]
fn call_order_and_locks() {
    let (model, _a, group, _b, inner) = Model::with_group(2);
    let (g1, g2) = (inner[0], inner[1]);
    let (s1, s2) = (model.item(g1).source, model.item(g2).source);

    ungroup(&model, group);

    let list = model.list(SCENE);
    let (n1, n2) = (list[1], list[2]);
    let calls = model.calls.borrow().clone();
    assert_eq!(
        calls,
        [
            (Call::IsGroup(group), [0, 0]),
            (Call::Parent(group), [0, 0]),
            (Call::GroupScene(group), [0, 0]),
            (Call::Addref(group), [0, 0]),
            (Call::SignalItemRemove(SCENE, group), [0, 0]),
            (Call::Lock(SCENE), [0, 0]),
            (Call::Parent(group), [1, 0]),
            (Call::Lock(GROUP_SCENE), [1, 0]),
            (Call::FirstItem(GROUP_SCENE), [1, 1]),
            (Call::Addref(g1), [1, 1]),
            (Call::RemoveGroupTransform(group, g1), [1, 1]),
            (Call::Source(g1), [1, 1]),
            (Call::AddInternal(SCENE, s1, group), [1, 1]),
            (Call::Parent(n1), [1, 1]),
            (Call::DuplicateItemData(n1, g1), [1, 1]),
            (Call::Parent(n1), [1, 1]),
            (Call::ApplyGroupTransform(g1, group), [1, 1]),
            (Call::Parent(group), [1, 1]),
            (Call::Parent(g1), [1, 1]),
            (Call::Next(g1), [1, 1]),
            (Call::Addref(g2), [1, 1]),
            (Call::RemoveGroupTransform(group, g2), [1, 1]),
            (Call::Source(g2), [1, 1]),
            (Call::AddInternal(SCENE, s2, n1), [1, 1]),
            (Call::Parent(n2), [1, 1]),
            (Call::DuplicateItemData(n2, g2), [1, 1]),
            (Call::Parent(n2), [1, 1]),
            (Call::Release(n1), [1, 1]),
            (Call::ApplyGroupTransform(g2, group), [1, 1]),
            (Call::Parent(group), [1, 1]),
            (Call::Parent(g2), [1, 1]),
            (Call::Next(g2), [1, 1]),
            (Call::Unlock(GROUP_SCENE), [1, 1]),
            (Call::Parent(group), [1, 0]),
            (Call::Detach(group), [1, 0]),
            (Call::Unlock(SCENE), [1, 0]),
            (Call::Release(n2), [0, 0]),
            (Call::Release(g1), [0, 0]),
            (Call::Release(g2), [0, 0]),
            (Call::Release(group), [0, 0]),
            (Call::Release(group), [0, 0]),
        ]
    );
}

/// ungroup2: the same ungroup, then "refresh" on the scene, after the
/// release, only when `signal` is true; the parent is read before.
#[test]
fn ungroup2_refreshes_only_when_asked() {
    for signal in [false, true] {
        let (model, a, group, b, inner) = Model::with_group(2);

        ungroup2(&model, Some(group), signal);

        let calls = model.calls();
        assert_eq!(
            calls[..4],
            [
                Call::Parent(group),
                Call::IsGroup(group),
                Call::Parent(group),
                Call::GroupScene(group),
            ]
        );
        let list = model.list(SCENE);
        assert_eq!(list.len(), 4);
        assert_eq!((list[0], list[3]), (a, b));
        let signals = model.signals();
        if signal {
            assert_eq!(
                calls[calls.len() - 2..],
                [Call::Release(group), Call::SignalRefresh(SCENE)]
            );
            assert_eq!(signals.len(), 2);
            assert_eq!(
                signals[1],
                Seen {
                    refresh: true,
                    scene: SCENE,
                    item: NULL,
                    listed: list,
                    locks: [0, 0],
                }
            );
        } else {
            assert_eq!(calls.last(), Some(&Call::Release(group)));
            assert_eq!(signals.len(), 1);
        }
        assert!(!signals[0].refresh);
        assert_eq!(model.list(GROUP_SCENE), inner);
    }
}

/// ungroup2 on a group with no parent (already removed): nothing after the
/// check, `signal` or not.
#[test]
fn ungroup2_detached_group() {
    let (model, a, group, b, inner) = Model::with_group(2);
    model.detach(group);
    model.calls.borrow_mut().clear();

    ungroup2(&model, Some(group), true);
    ungroup2(&model, Some(group), false);

    assert_eq!(model.calls(), [Call::Parent(group), Call::Parent(group)]);
    assert_eq!(model.list(SCENE), [a, b]);
    assert_eq!(model.list(GROUP_SCENE), inner);
    assert!(model.signals().is_empty());
    assert_eq!(model.item(group).refs, 1);
}

/// #7737: an item whose add is refused (its source was removed) is left out,
/// and the next one goes after the item before it.
#[test]
fn refused_items_are_left_out() {
    for refused in 1u32..8 {
        let (mut model, a, group, b, inner) = Model::with_group(3);
        let gone = |i: usize| refused & (1 << i) != 0;
        let sources: Vec<u32> = inner.iter().map(|&i| model.item(i).source).collect();
        model.refused = (0..3).filter(|&i| gone(i)).map(|i| sources[i]).collect();

        ungroup(&model, group);

        let list = model.list(SCENE);
        let left: Vec<u32> = (0..3).filter(|&i| !gone(i)).map(|i| sources[i]).collect();
        let (first, last) = (list[0], list[list.len() - 1]);
        assert_eq!((first, last), (a, b));
        let middle = &list[1..list.len() - 1];
        let got: Vec<u32> = middle.iter().map(|&i| model.item(i).source).collect();
        assert_eq!(got, left, "refused {refused:b}");
        assert!(middle.iter().all(|&i| model.item(i).refs == 1));
        // Every item is back in the group's frame, and goes with the group.
        for (i, &item) in (0..).zip(&inner) {
            assert_eq!(model.item(item).pos, 5 * i);
        }
        assert_eq!(model.item(group).refs, 0);
        assert_eq!(model.locks(), [0, 0]);
    }
}

/// #7814: a handler removes new items while they are added or copied. Nothing
/// is copied to an item in no scene, the next add never gets a freed item, and the items left keep their order between
/// the others.
#[test]
fn new_items_can_be_removed_by_handlers() {
    for (removed, in_copy) in (0u32..8).flat_map(|r| [(r, false), (r, true)]) {
        let (mut model, a, group, b, inner) = Model::with_group(3);
        let gone = |i: u32| removed & (1 << i) != 0;
        let sources: Vec<u32> = inner.iter().map(|&i| model.item(i).source).collect();
        let removed_sources = (0..3)
            .filter(|&i| gone(i))
            .map(|i| sources[i as usize])
            .collect();
        if in_copy {
            model.removed_in_copy = removed_sources;
        } else {
            model.removed_in_add = removed_sources;
        }

        ungroup(&model, group);

        let left: Vec<u32> = (0..3)
            .filter(|&i| !gone(i))
            .map(|i| sources[i as usize])
            .collect();
        let list = model.list(SCENE);
        assert_eq!((list[0], list[list.len() - 1]), (a, b));
        let middle = &list[1..list.len() - 1];
        let got: Vec<u32> = middle.iter().map(|&i| model.item(i).source).collect();
        assert_eq!(got, left, "removed {removed:b}");
        // Only the scene's reference is left, or none.
        for new in 7..model.items.borrow().len() {
            let new = u32::try_from(new).unwrap();
            assert_eq!(model.item(new).refs, u32::from(middle.contains(&new)));
        }
        assert_eq!(model.item(group).refs, 0);
        assert_eq!(model.locks(), [0, 0]);
    }
}

/// #7852: a handler removes the group in the first add. The item added stays,
/// the others go with the group, and the group is not taken out again.
#[test]
fn a_group_removed_in_an_add_ends_the_walk() {
    let (model, a, group, b, inner) = Model::with_group(3);
    model.lost_in_add.set(Some(group));

    ungroup(&model, group);

    let list = model.list(SCENE);
    assert_eq!(list.len(), 3);
    assert_eq!((list[0], list[2]), (a, b));
    assert_eq!(model.item(list[1]).source, model.item(inner[0]).source);
    assert_eq!(model.item(list[1]).refs, 1);
    assert_eq!(model.list(GROUP_SCENE), inner);
    assert!(inner.iter().all(|&i| model.item(i).refs == 1));
    assert_eq!(model.item(group).refs, 0);
    assert!(!model.calls().contains(&Call::Detach(group)));
    assert_eq!(model.locks(), [0, 0]);
}

/// #7852: a handler removes an item of the group in the first add. The one
/// being put back still gets its copy; one after it is left out; the walk
/// goes on.
#[test]
fn an_item_of_the_group_removed_in_an_add_does_not_stop_the_walk() {
    for lost in 0..3 {
        let (model, a, group, b, inner) = Model::with_group(3);
        model.lost_in_add.set(Some(inner[lost]));

        ungroup(&model, group);

        let list = model.list(SCENE);
        assert_eq!((list[0], list[list.len() - 1]), (a, b));
        let got: Vec<u32> = list[1..list.len() - 1]
            .iter()
            .map(|&i| model.item(i).source)
            .collect();
        let expected: Vec<u32> = (0..3)
            .filter(|&i| i == 0 || i != lost)
            .map(|i| model.item(inner[i]).source)
            .collect();
        assert_eq!(got, expected, "lost {lost}");
        for (i, &item) in inner.iter().enumerate() {
            assert_eq!(model.item(item).refs, u32::from(i != lost));
        }
        assert_eq!(model.item(group).refs, 0);
        assert_eq!(model.locks(), [0, 0]);
    }
}

/// #7738: the group left the scene before the lock was free. Nothing is added,
/// and it is not detached or released again.
#[test]
fn a_group_that_left_while_waiting_is_left_alone() {
    let (model, a, group, b, inner) = Model::with_group(2);
    model.group_leaves.set(Some(group));

    ungroup(&model, group);

    assert_eq!(model.list(SCENE), [a, b]);
    assert_eq!(model.list(GROUP_SCENE), inner);
    assert_eq!(model.item(group).refs, 1);
    assert_eq!(
        model.calls(),
        [
            Call::IsGroup(group),
            Call::Parent(group),
            Call::GroupScene(group),
            Call::Addref(group),
            Call::SignalItemRemove(SCENE, group),
            Call::Lock(SCENE),
            Call::Parent(group),
            Call::Unlock(SCENE),
            Call::Release(group),
        ]
    );
    assert_eq!(model.locks(), [0, 0]);
}

/// A group in no scene is left alone, with no signal.
#[test]
fn a_group_in_no_scene_is_left_alone() {
    let (model, _a, group, _b, _inner) = Model::with_group(1);
    model.items.borrow_mut()[group as usize].parent = NULL;

    ungroup(&model, group);

    assert_eq!(model.calls(), [Call::IsGroup(group), Call::Parent(group)]);
    assert_eq!(model.item(group).refs, 1);
}

/// #7738: the group left its scene right after the first look at its parent.
/// No NULL scene is locked or signalled, and the items stay in the group.
#[test]
fn a_group_that_left_after_the_first_look_is_left_alone() {
    for through_ungroup2 in [false, true] {
        let (model, a, group, b, inner) = Model::with_group(2);
        model.leaves_after_read.set(Some(group));

        if through_ungroup2 {
            ungroup2(&model, Some(group), true);
        } else {
            ungroup(&model, group);
        }

        assert_eq!(model.list(SCENE), [a, b]);
        assert_eq!(model.list(GROUP_SCENE), inner);
        assert!(model.signals().iter().all(|seen| seen.scene == SCENE));
        assert_eq!(model.item(group).refs, 1);
        assert_eq!(model.locks(), [0, 0]);
    }
}
