//! Tier 1 mirrors test_scene_add.c through the safe core. The model is a set
//! of scenes (each with its item list, its sources' tree, a group flag and
//! its `"item_add"` listeners' log) and sources (removed or not); the model
//! `obs_scene_add_internal()` refuses as the real one does. The real scenes,
//! hotkeys and signal handlers stay Tier 2 and Tier 3.
use obs_scene::scene_add::{Add, add};
use std::cell::RefCell;

/// Model ids: 0 is NULL. Scenes are sources too (`obs_scene_get_source`).
const NULL: u32 = 0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Call {
    AddInternal { scene: u32, source: u32 },
    Signal { scene: u32, item: u32 },
    Release { item: u32 },
}

/// What one `"item_add"` saw: the scene, the item, whether the item was
/// already in the scene's list and last in it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Seen {
    scene: u32,
    item: u32,
    listed: bool,
    last: bool,
}

/// A scene's items as (item id, source), first to last.
type Items = Vec<(u32, u32)>;

#[derive(Default)]
struct World {
    /// Source ids that are scenes, with their items.
    scenes: RefCell<Vec<(u32, Items)>>,
    removed: RefCell<Vec<u32>>,
    next_item: RefCell<u32>,
    signals: RefCell<Vec<Seen>>,
    calls: RefCell<Vec<Call>>,
}

impl World {
    fn new() -> Self {
        Self {
            next_item: RefCell::new(1000),
            ..Self::default()
        }
    }

    fn scene(&self, id: u32) -> u32 {
        self.scenes.borrow_mut().push((id, Vec::new()));
        id
    }

    fn items(&self, scene: u32) -> Items {
        self.scenes
            .borrow()
            .iter()
            .find(|(id, _)| *id == scene)
            .map(|(_, items)| items.clone())
            .unwrap_or_default()
    }

    /// Whether `source` is `target` or holds it anywhere in its tree.
    fn holds(&self, source: u32, target: u32) -> bool {
        source == target
            || self
                .items(source)
                .iter()
                .any(|&(_, child)| self.holds(child, target))
    }

    fn calls(&self) -> Vec<Call> {
        self.calls.borrow().clone()
    }

    fn add(&self, scene: u32, source: u32) -> Option<u32> {
        add(&Request {
            world: self,
            scene,
            source,
        })
    }
}

struct Request<'a> {
    world: &'a World,
    scene: u32,
    source: u32,
}

impl Add for Request<'_> {
    type Item = u32;

    fn add_internal(&self) -> Option<u32> {
        let world = self.world;
        world.calls.borrow_mut().push(Call::AddInternal {
            scene: self.scene,
            source: self.source,
        });
        if self.scene == NULL || self.source == NULL {
            return None;
        }
        if world.removed.borrow().contains(&self.source) {
            return None;
        }
        // obs_source_add_active_child(): the scene itself, or a source that
        // holds the scene, would recurse.
        if world.holds(self.source, self.scene) {
            return None;
        }
        let item = {
            let mut next = world.next_item.borrow_mut();
            *next += 1;
            *next
        };
        let mut scenes = world.scenes.borrow_mut();
        let (_, items) = scenes.iter_mut().find(|(id, _)| *id == self.scene)?;
        items.push((item, self.source));
        Some(item)
    }

    fn signal_item_add(&self, item: u32) {
        let world = self.world;
        world.calls.borrow_mut().push(Call::Signal {
            scene: self.scene,
            item,
        });
        let items = world.items(self.scene);
        world.signals.borrow_mut().push(Seen {
            scene: self.scene,
            item,
            listed: items.iter().any(|&(id, _)| id == item),
            last: items.last().map(|&(id, _)| id) == Some(item),
        });
    }

    fn release(&self, item: u32) {
        self.world.calls.borrow_mut().push(Call::Release { item });
    }
}

#[test]
fn null_scene_returns_null() {
    let world = World::new();
    assert_eq!(world.add(NULL, 7), None);
    assert_eq!(
        world.calls(),
        [Call::AddInternal {
            scene: NULL,
            source: 7
        }]
    );
    assert!(world.signals.borrow().is_empty());
}

#[test]
fn null_source_returns_null() {
    let world = World::new();
    let scene = world.scene(1);
    assert_eq!(world.add(scene, NULL), None);
    assert!(world.signals.borrow().is_empty());
    assert!(world.items(scene).is_empty());
}

#[test]
fn add_returns_item_and_signals() {
    let world = World::new();
    let scene = world.scene(1);
    let item = world.add(scene, 7).expect("item");
    assert_eq!(world.items(scene), [(item, 7)]);
    assert_eq!(
        *world.signals.borrow(),
        [Seen {
            scene,
            item,
            listed: true,
            last: true,
        }]
    );
}

#[test]
fn adds_append_in_order() {
    let world = World::new();
    let scene = world.scene(1);
    let first = world.add(scene, 7).expect("first");
    let second = world.add(scene, 8).expect("second");
    let third = world.add(scene, 7).expect("third");
    assert_ne!(first, third);
    assert_eq!(world.items(scene), [(first, 7), (second, 8), (third, 7)]);
    let seen: Vec<_> = world.signals.borrow().iter().map(|s| s.item).collect();
    assert_eq!(seen, [first, second, third]);
    assert!(world.signals.borrow().iter().all(|s| s.listed && s.last));
}

#[test]
fn recursion_returns_null() {
    let world = World::new();
    let outer = world.scene(1);
    let inner = world.scene(2);
    let nested = world.add(outer, inner).expect("nested");
    world.signals.borrow_mut().clear();
    assert_eq!(world.add(outer, outer), None);
    assert_eq!(world.add(inner, outer), None);
    assert!(world.signals.borrow().is_empty());
    assert_eq!(world.items(outer), [(nested, inner)]);
    assert!(world.items(inner).is_empty());
}

#[test]
fn removed_source_returns_null() {
    let world = World::new();
    let scene = world.scene(1);
    world.removed.borrow_mut().push(7);
    assert_eq!(world.add(scene, 7), None);
    assert!(world.signals.borrow().is_empty());
    assert!(world.items(scene).is_empty());
}

/// A group's scene is a scene of its own: the signal names it, not the
/// outer scene that holds the group.
#[test]
fn group_scene_signals_on_the_group() {
    let world = World::new();
    let scene = world.scene(1);
    let group = world.scene(3);
    world.add(scene, group).expect("group");
    world.signals.borrow_mut().clear();
    let item = world.add(group, 7).expect("item");
    assert_eq!(
        *world.signals.borrow(),
        [Seen {
            scene: group,
            item,
            listed: true,
            last: true,
        }]
    );
    assert_eq!(world.items(scene).len(), 1);
}

/// The add, then the signal with the item it returned; a failed add is the
/// only call.
#[test]
fn call_order() {
    let world = World::new();
    let scene = world.scene(1);
    let item = world.add(scene, 7).expect("item");
    assert_eq!(world.add(scene, NULL), None);
    assert_eq!(
        world.calls(),
        [
            Call::AddInternal { scene, source: 7 },
            Call::Signal { scene, item },
            Call::Release { item },
            Call::AddInternal {
                scene,
                source: NULL
            },
        ]
    );
}
