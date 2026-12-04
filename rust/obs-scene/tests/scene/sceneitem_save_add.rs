//! Tier 1 mirrors test_sceneitem_save_add.c through the safe core. The model
//! is a set of sources (name, UUID; a group holds its own items), scenes with
//! their item lists and `"item_add"` log, and arrays of saved elements; the
//! model `scene_save_item()`, `scene_load_item()` and `obs_data_array_enum()`
//! behave as the real ones do. The real scenes, `obs_data_t` and signals stay
//! Tier 2 and Tier 3.
use obs_scene::sceneitem_save_add::{AddItems, Restore, Save, add_items, restore, save};
use std::cell::RefCell;

/// Model ids: 0 is NULL.
const NULL: u32 = 0;

/// One saved element: the item's source by name and UUID, its id, and
/// whether it is a group child's backup.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Entry {
    name: String,
    uuid: String,
    id: u32,
    backup: bool,
}

/// One element of an array as `obs_data_array_enum()` hands it out: the
/// array and the index.
type Data = (u32, usize);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Call {
    SaveItem { arr: u32, item: u32 },
    Enum { arr: u32, scene: u32 },
    Load { scene: u32, data: Data },
    Signal { scene: u32, item: u32 },
}

/// What one `"item_add"` saw: the scene, the item, and whether the item was
/// already last in the scene's list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Seen {
    scene: u32,
    item: u32,
    last: bool,
}

/// A source: id, name, UUID; a group or scene also lists its items.
struct Source {
    id: u32,
    name: String,
    uuid: String,
    group: bool,
}

/// An item: (item id, source, the item's saved id).
type Item = (u32, u32, u32);

#[derive(Default)]
struct World {
    sources: RefCell<Vec<Source>>,
    /// Scenes (and group scenes) by source id, with their items in order.
    scenes: RefCell<Vec<(u32, Vec<Item>)>>,
    arrays: RefCell<Vec<(u32, Vec<Entry>)>>,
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

    fn source(&self, id: u32, name: &str) -> u32 {
        self.sources.borrow_mut().push(Source {
            id,
            name: name.into(),
            uuid: format!("uuid-{id}"),
            group: false,
        });
        id
    }

    fn scene(&self, id: u32) -> u32 {
        self.source(id, &format!("scene-{id}"));
        self.scenes.borrow_mut().push((id, Vec::new()));
        id
    }

    fn group(&self, id: u32, name: &str) -> u32 {
        self.source(id, name);
        self.sources.borrow_mut().last_mut().expect("group").group = true;
        self.scenes.borrow_mut().push((id, Vec::new()));
        id
    }

    fn array(&self, id: u32, entries: Vec<Entry>) -> u32 {
        self.arrays.borrow_mut().push((id, entries));
        id
    }

    fn entries(&self, arr: u32) -> Vec<Entry> {
        self.arrays
            .borrow()
            .iter()
            .find(|(id, _)| *id == arr)
            .map(|(_, e)| e.clone())
            .unwrap_or_default()
    }

    fn items(&self, scene: u32) -> Vec<Item> {
        self.scenes
            .borrow()
            .iter()
            .find(|(id, _)| *id == scene)
            .map(|(_, items)| items.clone())
            .unwrap_or_default()
    }

    /// `obs_scene_add()` as a fixture: no signal is recorded.
    fn put(&self, scene: u32, source: u32, saved_id: u32) -> u32 {
        let item = self.new_item();
        let mut scenes = self.scenes.borrow_mut();
        let (_, items) = scenes
            .iter_mut()
            .find(|(id, _)| *id == scene)
            .expect("scene");
        items.push((item, source, saved_id));
        item
    }

    fn new_item(&self) -> u32 {
        let mut next = self.next_item.borrow_mut();
        *next += 1;
        *next
    }

    fn item(&self, item: u32) -> Item {
        self.scenes
            .borrow()
            .iter()
            .flat_map(|(_, items)| items.iter().copied())
            .find(|&(id, _, _)| id == item)
            .expect("item")
    }

    fn entry(&self, item: Item, backup: bool) -> Entry {
        let sources = self.sources.borrow();
        let source = sources.iter().find(|s| s.id == item.1).expect("source");
        Entry {
            name: source.name.clone(),
            uuid: source.uuid.clone(),
            id: item.2,
            backup,
        }
    }

    fn is_group(&self, source: u32) -> bool {
        self.sources
            .borrow()
            .iter()
            .any(|s| s.id == source && s.group)
    }

    fn calls(&self) -> Vec<Call> {
        self.calls.borrow().clone()
    }

    fn save(&self, item: u32, arr: u32) {
        save(&SaveRequest {
            world: self,
            item,
            arr,
        });
    }

    fn add(&self, scene: u32, arr: u32) {
        add_items(&AddRequest {
            world: self,
            scene,
            arr,
        });
    }

    /// The model `scene_save_item(arr, item, backup)`.
    fn save_item(&self, arr: u32, item: u32, backup: bool) {
        let it = self.item(item);
        let entry = self.entry(it, backup);
        if self.is_group(it.1) {
            for (child, _, _) in self.items(it.1) {
                self.save_item(arr, child, true);
            }
        }
        if let Some((_, entries)) = self
            .arrays
            .borrow_mut()
            .iter_mut()
            .find(|(id, _)| *id == arr)
        {
            entries.push(entry);
        }
    }

    /// The model `scene_load_item(scene, data)`.
    fn load_item(&self, scene: u32, data: Data) {
        self.calls.borrow_mut().push(Call::Load { scene, data });
        let entry = self.entries(data.0)[data.1].clone();
        if entry.backup {
            return;
        }
        let found = {
            let sources = self.sources.borrow();
            sources
                .iter()
                .find(|s| s.uuid == entry.uuid)
                .or_else(|| sources.iter().find(|s| s.name == entry.name))
                .map(|s| s.id)
        };
        let Some(source) = found else {
            return;
        };
        assert_ne!(
            scene, NULL,
            "the real scene_load_item() dereferences a NULL scene here"
        );
        let item = self.put(scene, source, entry.id);
        self.calls.borrow_mut().push(Call::Signal { scene, item });
        let last = self.items(scene).last().map(|&(id, _, _)| id) == Some(item);
        self.signals.borrow_mut().push(Seen { scene, item, last });
    }
}

struct SaveRequest<'a> {
    world: &'a World,
    item: u32,
    arr: u32,
}

impl Save for SaveRequest<'_> {
    fn save_item(&self) {
        self.world.calls.borrow_mut().push(Call::SaveItem {
            arr: self.arr,
            item: self.item,
        });
        self.world.save_item(self.arr, self.item, false);
    }
}

/// `sceneitem_restore()`'s `vp`: the scene.
struct RestoreRequest<'a> {
    world: &'a World,
    scene: u32,
}

impl Restore for RestoreRequest<'_> {
    type Data = Data;

    fn load_item(&self, data: Data) {
        self.world.load_item(self.scene, data);
    }
}

struct AddRequest<'a> {
    world: &'a World,
    scene: u32,
    arr: u32,
}

impl AddItems for AddRequest<'_> {
    /// The model `obs_data_array_enum(arr, sceneitem_restore, scene)`.
    fn enum_restore(&self) {
        let world = self.world;
        world.calls.borrow_mut().push(Call::Enum {
            arr: self.arr,
            scene: self.scene,
        });
        let count = world.entries(self.arr).len();
        for index in 0..count {
            restore(
                &RestoreRequest {
                    world,
                    scene: self.scene,
                },
                (self.arr, index),
            );
        }
    }
}

fn entry(name: &str, uuid: &str, backup: bool) -> Entry {
    Entry {
        name: name.into(),
        uuid: uuid.into(),
        id: 0,
        backup,
    }
}

#[test]
fn save_plain_item() {
    let world = World::new();
    let scene = world.scene(1);
    let input = world.source(7, "input");
    let item = world.put(scene, input, 77);
    let arr = world.array(50, Vec::new());
    world.save(item, arr);
    assert_eq!(
        world.entries(arr),
        [Entry {
            name: "input".into(),
            uuid: "uuid-7".into(),
            id: 77,
            backup: false,
        }]
    );
    assert_eq!(world.items(scene), [(item, input, 77)]);
}

#[test]
fn save_appends_in_order() {
    let world = World::new();
    let scene = world.scene(1);
    let first = world.put(scene, world.source(7, "first"), 1);
    let second = world.put(scene, world.source(8, "second"), 2);
    let arr = world.array(50, vec![entry("already-there", "", false)]);
    world.save(second, arr);
    world.save(first, arr);
    world.save(second, arr);
    let names: Vec<_> = world.entries(arr).into_iter().map(|e| e.name).collect();
    assert_eq!(names, ["already-there", "second", "first", "second"]);
}

#[test]
fn save_group_children_first() {
    let world = World::new();
    let scene = world.scene(1);
    let group = world.group(3, "group");
    let item = world.put(scene, group, 1);
    world.put(group, world.source(7, "a"), 1);
    world.put(group, world.source(8, "b"), 2);
    let arr = world.array(50, Vec::new());
    world.save(item, arr);
    let seen: Vec<_> = world
        .entries(arr)
        .into_iter()
        .map(|e| (e.name, e.backup))
        .collect();
    assert_eq!(
        seen,
        [
            ("a".into(), true),
            ("b".into(), true),
            ("group".to_string(), false)
        ]
    );
}

#[test]
fn save_null_array() {
    let world = World::new();
    let scene = world.scene(1);
    let item = world.put(scene, world.source(7, "input"), 1);
    world.save(item, NULL);
    assert_eq!(world.calls(), [Call::SaveItem { arr: NULL, item }]);
    assert_eq!(world.items(scene).len(), 1);
}

#[test]
fn add_restores_in_order() {
    let world = World::new();
    let src = world.scene(1);
    let dst = world.scene(2);
    let first_input = world.source(7, "first");
    let second_input = world.source(8, "second");
    let first = world.put(src, first_input, 500);
    let second = world.put(src, second_input, 600);
    let kept = world.put(dst, world.source(9, "kept"), 1);
    let arr = world.array(50, Vec::new());
    world.save(second, arr);
    world.save(first, arr);
    world.add(dst, arr);
    let items = world.items(dst);
    assert_eq!(items.len(), 3);
    assert_eq!(items[0].0, kept);
    assert_eq!((items[1].1, items[1].2), (second_input, 600));
    assert_eq!((items[2].1, items[2].2), (first_input, 500));
    assert_eq!(
        *world.signals.borrow(),
        [
            Seen {
                scene: dst,
                item: items[1].0,
                last: true
            },
            Seen {
                scene: dst,
                item: items[2].0,
                last: true
            },
        ]
    );
    assert_eq!(world.items(src).len(), 2);
}

#[test]
fn add_skips_missing_and_backups() {
    let world = World::new();
    let dst = world.scene(2);
    let input = world.source(7, "input");
    let arr = world.array(
        50,
        vec![
            entry("missing", "", false),
            entry("input", "", true),
            entry("input", "", false),
        ],
    );
    world.add(dst, arr);
    let items = world.items(dst);
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].1, input);
    assert_eq!(world.signals.borrow().len(), 1);
    assert_eq!(world.signals.borrow()[0].item, items[0].0);
}

#[test]
fn add_group_round_trip() {
    let world = World::new();
    let src = world.scene(1);
    let dst = world.scene(2);
    let group = world.group(3, "group");
    let item = world.put(src, group, 1);
    world.put(group, world.source(7, "a"), 1);
    let arr = world.array(50, Vec::new());
    world.save(item, arr);
    assert_eq!(world.entries(arr).len(), 2);
    world.add(dst, arr);
    let items = world.items(dst);
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].1, group);
    assert_eq!(world.signals.borrow().len(), 1);
    assert_eq!(world.items(group).len(), 1);
}

#[test]
fn add_null_cases() {
    let world = World::new();
    let dst = world.scene(2);
    world.add(dst, NULL);
    let empty = world.array(50, Vec::new());
    world.add(NULL, empty);
    world.add(NULL, NULL);
    let missing = world.array(51, vec![entry("missing", "", false)]);
    world.add(NULL, missing);
    assert!(world.signals.borrow().is_empty());
    assert!(world.items(dst).is_empty());
    assert_eq!(
        world.calls(),
        [
            Call::Enum {
                arr: NULL,
                scene: dst
            },
            Call::Enum {
                arr: empty,
                scene: NULL
            },
            Call::Enum {
                arr: NULL,
                scene: NULL
            },
            Call::Enum {
                arr: missing,
                scene: NULL
            },
            Call::Load {
                scene: NULL,
                data: (missing, 0)
            },
        ]
    );
}

/// `sceneitem_restore(data, vp)` alone loads that one element into the scene.
#[test]
fn restore_loads_one_element() {
    let world = World::new();
    let dst = world.scene(2);
    let input = world.source(7, "input");
    let arr = world.array(
        50,
        vec![entry("other", "", false), entry("input", "", false)],
    );
    restore(
        &RestoreRequest {
            world: &world,
            scene: dst,
        },
        (arr, 1),
    );
    assert_eq!(world.items(dst).len(), 1);
    assert_eq!(world.items(dst)[0].1, input);
    assert_eq!(
        world.calls()[0],
        Call::Load {
            scene: dst,
            data: (arr, 1)
        }
    );
}

/// The save is one scene_save_item() with the arguments as passed; the add is
/// one enumeration, then each element's load (and its signal) in order.
#[test]
fn call_order() {
    let world = World::new();
    let src = world.scene(1);
    let dst = world.scene(2);
    let a = world.put(src, world.source(7, "a"), 1);
    let b = world.put(src, world.source(8, "b"), 2);
    let arr = world.array(50, Vec::new());
    world.save(a, arr);
    world.save(b, arr);
    world.add(dst, arr);
    let calls = world.calls();
    let items = world.items(dst);
    assert_eq!(
        calls,
        [
            Call::SaveItem { arr, item: a },
            Call::SaveItem { arr, item: b },
            Call::Enum { arr, scene: dst },
            Call::Load {
                scene: dst,
                data: (arr, 0)
            },
            Call::Signal {
                scene: dst,
                item: items[0].0
            },
            Call::Load {
                scene: dst,
                data: (arr, 1)
            },
            Call::Signal {
                scene: dst,
                item: items[1].0
            },
        ]
    );
}
