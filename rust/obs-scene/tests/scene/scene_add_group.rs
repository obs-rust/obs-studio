//! Tier 1 mirrors test_scene_add_group.c through the safe core. The model is
//! a set of scenes (each with its item list) and items (a group flag and,
//! for a group, its own scene); the model `obs_scene_insert_group()` refuses,
//! creates, places and moves as the real one does, and fires `"item_add"`
//! only when items moved. The real scenes, groups and signal handlers stay
//! Tier 2 and Tier 3.
use obs_scene::scene_add_group::{InsertGroup, add_group, add_group2, insert_group2};
use std::cell::RefCell;

/// Model ids: 0 is NULL.
const NULL: u32 = 0;

#[derive(Clone, Debug, PartialEq, Eq)]
enum Call {
    /// `obs_scene_insert_group(scene, name, items, count)`; `None` is `NULL,
    /// 0`.
    Insert {
        scene: u32,
        name: u32,
        items: Option<Vec<u32>>,
    },
    Refresh {
        scene: u32,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Signal {
    /// `"item_add"` with the scene, the item and the scene's list then.
    ItemAdd {
        scene: u32,
        item: u32,
        listed: Vec<u32>,
    },
    /// `"refresh"` with the scene and the scene's list then.
    Refresh { scene: u32, listed: Vec<u32> },
}

#[derive(Clone, Copy, Debug)]
struct Item {
    id: u32,
    parent: u32,
    /// For a group, its own scene.
    group_scene: Option<u32>,
}

#[derive(Default)]
struct World {
    /// Scene ids with their item ids, first to last.
    scenes: RefCell<Vec<(u32, Vec<u32>)>>,
    items: RefCell<Vec<Item>>,
    next_id: RefCell<u32>,
    signals: RefCell<Vec<Signal>>,
    calls: RefCell<Vec<Call>>,
}

impl World {
    fn new() -> Self {
        Self {
            next_id: RefCell::new(1000),
            ..Self::default()
        }
    }

    fn fresh(&self) -> u32 {
        let mut next = self.next_id.borrow_mut();
        *next += 1;
        *next
    }

    fn scene(&self) -> u32 {
        let id = self.fresh();
        self.scenes.borrow_mut().push((id, Vec::new()));
        id
    }

    fn list(&self, scene: u32) -> Vec<u32> {
        self.scenes
            .borrow()
            .iter()
            .find(|(id, _)| *id == scene)
            .map(|(_, items)| items.clone())
            .unwrap_or_default()
    }

    fn set_list(&self, scene: u32, list: Vec<u32>) {
        let mut scenes = self.scenes.borrow_mut();
        let entry = scenes.iter_mut().find(|(id, _)| *id == scene).unwrap();
        entry.1 = list;
    }

    fn item(&self, id: u32) -> Item {
        *self.items.borrow().iter().find(|i| i.id == id).unwrap()
    }

    fn set_parent(&self, id: u32, parent: u32) {
        let mut items = self.items.borrow_mut();
        items.iter_mut().find(|i| i.id == id).unwrap().parent = parent;
    }

    /// `obs_scene_add()`: a plain item at the end of `scene`.
    fn add(&self, scene: u32) -> u32 {
        let id = self.fresh();
        self.items.borrow_mut().push(Item {
            id,
            parent: scene,
            group_scene: None,
        });
        let mut list = self.list(scene);
        list.push(id);
        self.set_list(scene, list);
        id
    }

    fn calls(&self) -> Vec<Call> {
        self.calls.borrow().clone()
    }

    fn signals(&self) -> Vec<Signal> {
        self.signals.borrow().clone()
    }

    fn request(&self, scene: u32, name: u32) -> Request<'_> {
        Request {
            world: self,
            scene,
            name,
        }
    }
}

struct Request<'a> {
    world: &'a World,
    scene: u32,
    name: u32,
}

impl<'a> InsertGroup for Request<'a> {
    type Item = u32;
    type Items = &'a [u32];

    fn insert_group(&self, items: Option<&'a [u32]>) -> Option<u32> {
        let world = self.world;
        world.calls.borrow_mut().push(Call::Insert {
            scene: self.scene,
            name: self.name,
            items: items.map(<[u32]>::to_vec),
        });
        if self.scene == NULL {
            return None;
        }
        let items = items.unwrap_or_default();
        // Don't allow groups or sub-items of other groups, last to first.
        for &id in items.iter().rev() {
            let item = world.item(id);
            if item.parent != self.scene || item.group_scene.is_some() {
                return None;
            }
        }
        let group_scene = world.scene();
        let group = world.fresh();
        world.items.borrow_mut().push(Item {
            id: group,
            parent: self.scene,
            group_scene: Some(group_scene),
        });
        let mut list = world.list(self.scene);
        match items.last() {
            Some(last) => {
                let at = list.iter().position(|id| id == last).unwrap();
                list.insert(at + 1, group);
            }
            None => list.push(group),
        }
        if items.is_empty() {
            world.set_list(self.scene, list);
            return Some(group);
        }
        list.retain(|id| !items.contains(id));
        world.set_list(self.scene, list);
        world.set_list(group_scene, items.to_vec());
        for &id in items {
            world.set_parent(id, group_scene);
        }
        world.signals.borrow_mut().push(Signal::ItemAdd {
            scene: self.scene,
            item: group,
            listed: world.list(self.scene),
        });
        Some(group)
    }

    fn signal_refresh(&self) {
        let world = self.world;
        world
            .calls
            .borrow_mut()
            .push(Call::Refresh { scene: self.scene });
        world.signals.borrow_mut().push(Signal::Refresh {
            scene: self.scene,
            listed: world.list(self.scene),
        });
    }
}

const NAME: u32 = 7;

fn insert(scene: u32, items: Option<&[u32]>) -> Call {
    Call::Insert {
        scene,
        name: NAME,
        items: items.map(<[u32]>::to_vec),
    }
}

/// A new, empty group item last in `scene`.
fn assert_empty_group(world: &World, scene: u32, group: Option<u32>) -> u32 {
    let group = group.expect("a group item");
    let item = world.item(group);
    assert_eq!(item.parent, scene);
    let inner = item.group_scene.expect("a group");
    assert!(world.list(inner).is_empty());
    assert_eq!(world.list(scene).last(), Some(&group));
    group
}

#[test]
fn null_scene_returns_null() {
    let world = World::new();
    let other = world.scene();
    let item = world.add(other);
    let items = [item];
    let request = world.request(NULL, NAME);
    assert_eq!(add_group(&request), None);
    assert_eq!(add_group2(&request, false), None);
    assert_eq!(add_group2(&request, true), None);
    assert_eq!(insert_group2(&request, None, true), None);
    assert_eq!(insert_group2(&request, Some(&items), true), None);
    assert_eq!(insert_group2(&request, Some(&items), false), None);
    assert_eq!(
        world.calls(),
        [
            insert(NULL, None),
            insert(NULL, None),
            insert(NULL, None),
            insert(NULL, None),
            insert(NULL, Some(&items)),
            insert(NULL, Some(&items)),
        ]
    );
    assert!(world.signals().is_empty());
    assert_eq!(world.list(other), [item]);
}

#[test]
fn add_group_appends_without_signals() {
    let world = World::new();
    let scene = world.scene();
    let first = world.add(scene);
    let request = world.request(scene, NAME);
    let group = assert_empty_group(&world, scene, add_group(&request));
    let second = assert_empty_group(&world, scene, add_group(&request));
    assert_ne!(group, second);
    assert_eq!(world.list(scene), [first, group, second]);
    assert_eq!(world.calls(), [insert(scene, None), insert(scene, None)]);
    assert!(world.signals().is_empty());
}

#[test]
fn add_group2_refreshes_only_when_asked() {
    let world = World::new();
    let scene = world.scene();
    let request = world.request(scene, NAME);
    let quiet = assert_empty_group(&world, scene, add_group2(&request, false));
    assert_eq!(world.calls(), [insert(scene, None)]);
    assert!(world.signals().is_empty());

    let loud = assert_empty_group(&world, scene, add_group2(&request, true));
    assert_eq!(
        world.calls(),
        [
            insert(scene, None),
            insert(scene, None),
            Call::Refresh { scene }
        ]
    );
    assert_eq!(
        world.signals(),
        [Signal::Refresh {
            scene,
            listed: vec![quiet, loud]
        }]
    );
}

#[test]
fn insert_group2_without_items() {
    let world = World::new();
    let scene = world.scene();
    let item = world.add(scene);
    let request = world.request(scene, NAME);
    let none: &[u32] = &[];
    let a = assert_empty_group(&world, scene, insert_group2(&request, None, false));
    let b = assert_empty_group(&world, scene, insert_group2(&request, Some(none), false));
    assert!(world.signals().is_empty());
    let c = assert_empty_group(&world, scene, insert_group2(&request, None, true));
    let d = assert_empty_group(&world, scene, insert_group2(&request, Some(none), true));
    assert_eq!(world.list(scene), [item, a, b, c, d]);
    assert_eq!(
        world.calls(),
        [
            insert(scene, None),
            insert(scene, Some(none)),
            insert(scene, None),
            Call::Refresh { scene },
            insert(scene, Some(none)),
            Call::Refresh { scene },
        ]
    );
    assert_eq!(
        world.signals(),
        [
            Signal::Refresh {
                scene,
                listed: vec![item, a, b, c]
            },
            Signal::Refresh {
                scene,
                listed: vec![item, a, b, c, d]
            },
        ]
    );
}

fn moves_items(signal: bool) {
    let world = World::new();
    let scene = world.scene();
    let w = world.add(scene);
    let a = world.add(scene);
    let x = world.add(scene);
    let b = world.add(scene);
    let y = world.add(scene);
    let items = [b, a];
    let request = world.request(scene, NAME);
    let group = insert_group2(&request, Some(&items), signal).expect("a group item");

    let inner = world.item(group).group_scene.expect("a group");
    assert_eq!(world.list(inner), [b, a]);
    assert_eq!(world.item(a).parent, inner);
    assert_eq!(world.item(b).parent, inner);
    // The group went in after `a`, the array's last item.
    assert_eq!(world.list(scene), [w, group, x, y]);

    let mut calls = vec![insert(scene, Some(&items))];
    let mut signals = vec![Signal::ItemAdd {
        scene,
        item: group,
        listed: vec![w, group, x, y],
    }];
    if signal {
        calls.push(Call::Refresh { scene });
        signals.push(Signal::Refresh {
            scene,
            listed: vec![w, group, x, y],
        });
    }
    assert_eq!(world.calls(), calls);
    assert_eq!(world.signals(), signals);
}

#[test]
fn insert_group2_moves_items_quiet() {
    moves_items(false);
}

#[test]
fn insert_group2_moves_items_refresh() {
    moves_items(true);
}

#[test]
fn insert_group2_refuses() {
    let world = World::new();
    let scene = world.scene();
    let other = world.scene();
    let mine = world.add(scene);
    let request = world.request(scene, NAME);
    let group = assert_empty_group(&world, scene, add_group2(&request, false));
    let foreign = world.add(other);
    world.calls.borrow_mut().clear();

    let with_foreign = [mine, foreign];
    let with_group = [group, mine];
    for signal in [false, true] {
        assert_eq!(insert_group2(&request, Some(&with_foreign), signal), None);
        assert_eq!(insert_group2(&request, Some(&with_group), signal), None);
    }
    assert_eq!(
        world.calls(),
        [
            insert(scene, Some(&with_foreign)),
            insert(scene, Some(&with_group)),
            insert(scene, Some(&with_foreign)),
            insert(scene, Some(&with_group)),
        ]
    );
    assert!(world.signals().is_empty());
    assert_eq!(world.list(scene), [mine, group]);
    assert_eq!(world.item(mine).parent, scene);
    assert_eq!(world.item(foreign).parent, other);
}

/// The scene and name reach `obs_scene_insert_group()` as passed, NULL name
/// included, and `"refresh"` follows it on the same scene.
#[test]
fn arguments_pass_through_in_order() {
    let world = World::new();
    let scene = world.scene();
    let request = world.request(scene, NULL);
    let item = world.add(scene);
    let items = [item];
    let group = insert_group2(&request, Some(&items), true);
    assert!(group.is_some());
    assert_eq!(
        world.calls(),
        [
            Call::Insert {
                scene,
                name: NULL,
                items: Some(vec![item]),
            },
            Call::Refresh { scene },
        ]
    );
}
