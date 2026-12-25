//! Tier 1 mirrors test_scene_duplicate.c and the duplicate cases of
//! test_scene_dup_copy_lifetime.c, test_scene_dup_group_children.c and
//! test_scene_dup_group_name.c through the safe core. The model is a set of
//! scenes (each an item list with its lock depth, fields and group flag),
//! items (source, group flag, references) and sources (references, name, the
//! group scene they show, removed), with every step logged. A hook on the
//! add can change the new scene as a signal handler would. The real scenes,
//! mutexes, references and copies stay Tier 2 and Tier 3.
use obs_scene::scene_duplicate::{Duplicate, duplicate};
use obs_source::source_duplicate::{DUP_COPY, DUP_PRIVATE_COPY, DUP_PRIVATE_REFS, DUP_REFS, Reuse};
use std::collections::BTreeMap;

const ALL_TYPES: [i32; 4] = [DUP_REFS, DUP_COPY, DUP_PRIVATE_REFS, DUP_PRIVATE_COPY];

/// The name passed to the top-level call.
const GIVEN: u32 = 9000;
/// The old scene.
const OLD: u32 = 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Call {
    NullScene,
    Lock(u32),
    Unlock(u32),
    First(u32),
    Next(u32),
    ItemAddref(u32),
    ItemRelease(u32),
    Create(u32, u32, bool),
    CopyFields(u32, u32),
    CopyFilters(u32, u32),
    CopySettings(u32, u32),
    IsGroup(u32),
    ItemIsGroup(u32),
    ItemSource(u32),
    GroupScene(u32),
    SceneSource(u32),
    SourceName(u32),
    GetRef(u32),
    DuplicateSource(u32, Option<u32>, bool),
    Add(u32, u32),
    InScene(u32, u32),
    CopyItemData(u32, u32),
    ReleaseSource(Option<u32>),
    Resize(u32),
}

#[derive(Clone, Debug, Default)]
struct SceneModel {
    items: Vec<u32>,
    is_group: bool,
    /// Stands for the stored size, custom_size, absolute_coordinates and
    /// last_width/last_height together.
    fields: u32,
    filters: u32,
    settings: u32,
    depth: i32,
    source: u32,
    name: u32,
    private: bool,
}

#[derive(Clone, Debug, Default)]
struct ItemModel {
    source: u32,
    is_group: bool,
    refs: i32,
    /// The item the data was copied from.
    data_of: Option<u32>,
}

#[derive(Clone, Debug, Default)]
struct SourceModel {
    refs: i32,
    name: u32,
    group: Option<u32>,
    removed: bool,
    private: bool,
    /// obs_source_duplicate() gives NULL for it.
    no_copy: bool,
    /// The source it is a copy of.
    copy_of: Option<u32>,
}

/// What the add of each item saw: the old scene's lock depth and the old
/// items' references.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Seen {
    depth: i32,
    old_refs: Vec<i32>,
}

type Hook = Box<dyn FnMut(&mut Model, u32)>;

#[derive(Default)]
struct Model {
    scenes: BTreeMap<u32, SceneModel>,
    items: BTreeMap<u32, ItemModel>,
    sources: BTreeMap<u32, SourceModel>,
    calls: Vec<Call>,
    seen: Vec<Seen>,
    next_scene: u32,
    next_item: u32,
    next_source: u32,
    /// The C's obs_scene_duplicate_reuse(): the new scene's item at the
    /// earlier item's index.
    reuse_at_index: bool,
    /// Runs after each add, with the new item.
    hook: Option<Hook>,
    /// Runs during each copy, with the new item.
    copy_hook: Option<Hook>,
}

impl Model {
    fn new() -> Self {
        let mut model = Self {
            next_scene: 2,
            next_item: 100,
            next_source: 200,
            ..Self::default()
        };
        model.scenes.insert(
            OLD,
            SceneModel {
                fields: 77,
                filters: 5,
                settings: 6,
                source: 199,
                name: 199,
                ..SceneModel::default()
            },
        );
        model.sources.insert(
            199,
            SourceModel {
                refs: 1,
                name: 199,
                group: None,
                ..SourceModel::default()
            },
        );
        model
    }

    fn input(&mut self) -> u32 {
        let id = self.next_source;
        self.next_source += 1;
        self.sources.insert(
            id,
            SourceModel {
                refs: 1,
                name: id,
                ..SourceModel::default()
            },
        );
        id
    }

    /// A new item of `source` at the end of `scene`, as obs_scene_add().
    fn put(&mut self, scene: u32, source: u32, is_group: bool) -> u32 {
        let id = self.next_item;
        self.next_item += 1;
        self.items.insert(
            id,
            ItemModel {
                source,
                is_group,
                refs: 1,
                data_of: None,
            },
        );
        self.sources.get_mut(&source).unwrap().refs += 1;
        self.scenes.get_mut(&scene).unwrap().items.push(id);
        id
    }

    /// A group in `scene` holding a new group scene with `inner` sources.
    fn group(&mut self, scene: u32, inner: &[u32]) -> (u32, u32) {
        let group_scene = self.next_scene;
        self.next_scene += 1;
        let source = self.input();
        self.sources.get_mut(&source).unwrap().group = Some(group_scene);
        self.scenes.insert(
            group_scene,
            SceneModel {
                is_group: true,
                fields: 88,
                source,
                name: source,
                ..SceneModel::default()
            },
        );
        for &input in inner {
            self.put(group_scene, input, false);
        }
        (self.put(scene, source, true), group_scene)
    }

    fn run(&mut self, dup_type: i32) -> Option<u32> {
        duplicate(self, Some(OLD), GIVEN, dup_type)
    }

    fn sources_of(&self, scene: u32) -> Vec<u32> {
        self.scenes[&scene]
            .items
            .iter()
            .map(|item| self.items[item].source)
            .collect()
    }

    fn refs(&self, source: u32) -> i32 {
        self.sources[&source].refs
    }

    fn item_refs(&self, scene: u32) -> Vec<i32> {
        self.scenes[&scene]
            .items
            .iter()
            .map(|item| self.items[item].refs)
            .collect()
    }

    fn count(&self, call: Call) -> usize {
        self.calls.iter().filter(|&&c| c == call).count()
    }

    fn position(&self, call: Call) -> usize {
        self.calls
            .iter()
            .position(|&c| c == call)
            .unwrap_or_else(|| panic!("{call:?} not called"))
    }

    /// Whether the item is in some scene.
    fn listed(&self, item: u32) -> bool {
        self.scenes.values().any(|s| s.items.contains(&item))
    }

    /// obs_sceneitem_remove() of a new scene's item, as a signal handler.
    fn remove(&mut self, scene: u32, item: u32) {
        self.scenes
            .get_mut(&scene)
            .unwrap()
            .items
            .retain(|&i| i != item);
        let source = self.items[&item].source;
        self.items.get_mut(&item).unwrap().refs -= 1;
        self.sources.get_mut(&source).unwrap().refs -= 1;
    }
}

impl Duplicate for Model {
    type Scene = u32;
    type Item = u32;
    type Source = u32;
    type Name = u32;

    fn null_scene(&mut self) {
        self.calls.push(Call::NullScene);
    }

    fn lock(&mut self, scene: u32) {
        self.calls.push(Call::Lock(scene));
        self.scenes.get_mut(&scene).unwrap().depth += 1;
    }

    fn unlock(&mut self, scene: u32) {
        self.calls.push(Call::Unlock(scene));
        self.scenes.get_mut(&scene).unwrap().depth -= 1;
    }

    fn first(&mut self, scene: u32) -> Option<u32> {
        self.calls.push(Call::First(scene));
        self.scenes[&scene].items.first().copied()
    }

    fn next(&mut self, item: u32) -> Option<u32> {
        self.calls.push(Call::Next(item));
        let list = &self
            .scenes
            .values()
            .find(|s| s.items.contains(&item))
            .expect("next of an unlisted item")
            .items;
        let at = list.iter().position(|&i| i == item).unwrap();
        list.get(at + 1).copied()
    }

    fn item_addref(&mut self, item: u32) {
        self.calls.push(Call::ItemAddref(item));
        self.items.get_mut(&item).unwrap().refs += 1;
    }

    fn item_release(&mut self, item: u32) {
        self.calls.push(Call::ItemRelease(item));
        self.items.get_mut(&item).unwrap().refs -= 1;
    }

    fn create(&mut self, scene: u32, name: u32, private: bool) -> u32 {
        self.calls.push(Call::Create(scene, name, private));
        let id = self.next_scene;
        self.next_scene += 1;
        let source = self.next_source;
        self.next_source += 1;
        self.sources.insert(
            source,
            SourceModel {
                refs: 1,
                name,
                private,
                ..SourceModel::default()
            },
        );
        self.scenes.insert(
            id,
            SceneModel {
                source,
                name,
                private,
                ..SceneModel::default()
            },
        );
        id
    }

    fn copy_fields(&mut self, new_scene: u32, scene: u32) {
        self.calls.push(Call::CopyFields(new_scene, scene));
        let old = self.scenes[&scene].clone();
        let new = self.scenes.get_mut(&new_scene).unwrap();
        new.is_group = old.is_group;
        new.fields = old.fields;
    }

    fn copy_filters(&mut self, new_scene: u32, scene: u32) {
        self.calls.push(Call::CopyFilters(new_scene, scene));
        let filters = self.scenes[&scene].filters;
        self.scenes.get_mut(&new_scene).unwrap().filters = filters;
    }

    fn copy_private_settings(&mut self, new_scene: u32, scene: u32) {
        self.calls.push(Call::CopySettings(new_scene, scene));
        let settings = self.scenes[&scene].settings;
        self.scenes.get_mut(&new_scene).unwrap().settings = settings;
    }

    fn is_group(&mut self, scene: u32) -> bool {
        self.calls.push(Call::IsGroup(scene));
        self.scenes[&scene].is_group
    }

    fn item_is_group(&mut self, item: u32) -> bool {
        self.calls.push(Call::ItemIsGroup(item));
        self.items[&item].is_group
    }

    fn item_source(&mut self, item: u32) -> u32 {
        self.calls.push(Call::ItemSource(item));
        self.items[&item].source
    }

    fn group_scene(&mut self, source: u32) -> Option<u32> {
        self.calls.push(Call::GroupScene(source));
        self.sources[&source].group
    }

    fn scene_source(&mut self, scene: u32) -> Option<u32> {
        self.calls.push(Call::SceneSource(scene));
        Some(self.scenes[&scene].source)
    }

    fn source_name(&mut self, source: u32) -> u32 {
        self.calls.push(Call::SourceName(source));
        self.sources[&source].name
    }

    fn get_ref(&mut self, source: u32) -> Option<u32> {
        self.calls.push(Call::GetRef(source));
        let model = self.sources.get_mut(&source).unwrap();
        if model.refs <= 0 {
            return None;
        }
        model.refs += 1;
        Some(source)
    }

    fn duplicate_source(&mut self, source: u32, name: Option<u32>, private: bool) -> Option<u32> {
        self.calls
            .push(Call::DuplicateSource(source, name, private));
        if self.sources[&source].no_copy {
            return None;
        }
        let id = self.next_source;
        self.next_source += 1;
        self.sources.insert(
            id,
            SourceModel {
                refs: 1,
                name: name.unwrap_or(id),
                private,
                copy_of: Some(source),
                ..SourceModel::default()
            },
        );
        Some(id)
    }

    fn add(&mut self, scene: u32, source: u32) -> Option<u32> {
        self.calls.push(Call::Add(scene, source));
        let old_refs = self.item_refs(OLD);
        self.seen.push(Seen {
            depth: self.scenes[&OLD].depth,
            old_refs,
        });
        if self.sources[&source].removed {
            return None;
        }
        let item = self.put(scene, source, false);
        // The caller's.
        self.items.get_mut(&item).unwrap().refs += 1;
        if let Some(mut hook) = self.hook.take() {
            hook(self, item);
            self.hook = Some(hook);
        }
        Some(item)
    }

    fn in_scene(&mut self, item: u32, scene: u32) -> bool {
        self.calls.push(Call::InScene(item, scene));
        assert!(self.items[&item].refs > 0, "a freed item");
        self.scenes[&scene].items.contains(&item)
    }

    fn copy_item_data(&mut self, new_item: u32, item: u32) {
        self.calls.push(Call::CopyItemData(new_item, item));
        assert!(self.listed(new_item), "a copy to an item in no scene");
        if let Some(mut hook) = self.copy_hook.take() {
            hook(self, new_item);
            self.copy_hook = Some(hook);
        }
        assert!(self.items[&new_item].refs > 0, "a freed item");
        self.items.get_mut(&new_item).unwrap().data_of = Some(item);
    }

    fn release_source(&mut self, source: Option<u32>) {
        self.calls.push(Call::ReleaseSource(source));
        if let Some(source) = source {
            self.sources.get_mut(&source).unwrap().refs -= 1;
        }
    }

    fn resize(&mut self, scene: u32) {
        self.calls.push(Call::Resize(scene));
    }

    fn reuse(&mut self, earlier: u32, source: u32, earlier_copied: bool) -> Reuse {
        if self.reuse_at_index && earlier == source {
            Reuse::AtIndex
        } else {
            obs_source::source_duplicate::reuse(earlier, source, earlier_copied)
        }
    }
}

fn private(dup_type: i32) -> bool {
    dup_type == DUP_PRIVATE_REFS || dup_type == DUP_PRIVATE_COPY
}

fn copies(dup_type: i32) -> bool {
    dup_type == DUP_COPY || dup_type == DUP_PRIVATE_COPY
}

#[test]
fn null_scene_logs_and_returns_none() {
    for dup_type in ALL_TYPES {
        let mut model = Model::new();
        assert_eq!(duplicate(&mut model, None, GIVEN, dup_type), None);
        assert_eq!(model.calls, [Call::NullScene]);
    }
}

/// An empty scene: the snapshot under the lock, the new scene with the
/// given name, private for the PRIVATE types, then its fields, filters and
/// private settings; no group, so no resize.
#[test]
fn empty_scene_copies_the_scene() {
    for dup_type in ALL_TYPES {
        let mut model = Model::new();
        let new = model.run(dup_type).unwrap();
        let p = private(dup_type);
        assert_eq!(
            model.calls,
            [
                Call::Lock(OLD),
                Call::First(OLD),
                Call::Unlock(OLD),
                Call::Create(OLD, GIVEN, p),
                Call::CopyFields(new, OLD),
                Call::CopyFilters(new, OLD),
                Call::CopySettings(new, OLD),
                Call::IsGroup(OLD),
                Call::IsGroup(new),
            ]
        );
        let scene = &model.scenes[&new];
        assert_eq!((scene.fields, scene.filters, scene.settings), (77, 5, 6));
        assert_eq!((scene.name, scene.private, scene.depth), (GIVEN, p, 0));
        assert!(scene.items.is_empty());
        assert_eq!(model.scenes[&OLD].depth, 0);
    }
}

/// Items A, B, C: the new scene lists theirs in order, each with the data
/// of its old item. REFS types share each source, COPY types copy it; a copy
/// keeps the source's name, which libobs makes unique when it is public.
#[test]
fn items_keep_order_and_data() {
    for dup_type in ALL_TYPES {
        let mut model = Model::new();
        let inputs = [model.input(), model.input(), model.input()];
        let old: Vec<u32> = inputs.iter().map(|&s| model.put(OLD, s, false)).collect();
        let before: Vec<i32> = inputs.iter().map(|&s| model.refs(s)).collect();

        let new = model.run(dup_type).unwrap();
        let sources = model.sources_of(new);
        assert_eq!(sources.len(), 3);
        for (i, &source) in sources.iter().enumerate() {
            let item = model.scenes[&new].items[i];
            assert_eq!(model.items[&item].data_of, Some(old[i]));
            assert_eq!(model.items[&item].refs, 1);
            if copies(dup_type) {
                let copy = &model.sources[&source];
                assert_eq!(copy.copy_of, Some(inputs[i]));
                assert_eq!(copy.private, private(dup_type));
                assert_eq!(
                    model.count(Call::DuplicateSource(
                        inputs[i],
                        Some(inputs[i]),
                        private(dup_type)
                    )),
                    1
                );
                // held by the new item only
                assert_eq!(copy.refs, 1);
                assert_eq!(model.refs(inputs[i]), before[i]);
            } else {
                assert_eq!(source, inputs[i]);
                assert_eq!(model.refs(inputs[i]), before[i] + 1);
            }
        }
        assert_eq!(model.item_refs(OLD), [1, 1, 1]);
    }
}

/// A copied source keeps the source's name, public or private. libobs makes
/// the copy's taken name unique in the context ("A" becomes "A 2"), not here.
/// Before #6115 a public copy was given no name and showed up as
/// `__unnamedNNNN` (obsproject/obs-studio#14149).
#[test]
fn a_copy_keeps_the_source_name() {
    for dup_type in [DUP_COPY, DUP_PRIVATE_COPY] {
        let mut model = Model::new();
        let a = model.input();
        model.put(OLD, a, false);

        let new = model.run(dup_type).unwrap();
        let sources = model.sources_of(new);
        assert_eq!(model.sources[&sources[0]].copy_of, Some(a));
        assert_eq!(
            model.count(Call::DuplicateSource(a, Some(a), private(dup_type))),
            1
        );
    }
}

/// Items A, B, A: a COPY copies A once and its two items share the copy; a
/// REFS shares A itself.
#[test]
fn a_source_used_twice_is_copied_once() {
    for dup_type in ALL_TYPES {
        let mut model = Model::new();
        let a = model.input();
        let b = model.input();
        model.put(OLD, a, false);
        model.put(OLD, b, false);
        model.put(OLD, a, false);
        let (a_refs, b_refs) = (model.refs(a), model.refs(b));

        let new = model.run(dup_type).unwrap();
        let sources = model.sources_of(new);
        assert_eq!(sources.len(), 3);
        assert_eq!(sources[0], sources[2]);
        assert_ne!(sources[0], sources[1]);
        if copies(dup_type) {
            let p = private(dup_type);
            assert_eq!(model.count(Call::DuplicateSource(a, Some(a), p)), 1);
            assert_eq!(model.refs(sources[0]), 2);
            assert_eq!(model.refs(sources[1]), 1);
            assert_eq!((model.refs(a), model.refs(b)), (a_refs, b_refs));
        } else {
            assert_eq!(sources, [a, b, a]);
            assert_eq!((model.refs(a), model.refs(b)), (a_refs + 2, b_refs + 1));
        }
    }
}

/// While the items are added the old scene is unlocked and every old item
/// holds the snapshot's reference; afterwards every reference taken is
/// released, NULL copies included, after the snapshot's.
#[test]
fn snapshot_held_while_adding_then_released() {
    for dup_type in ALL_TYPES {
        let mut model = Model::new();
        let a = model.input();
        let b = model.input();
        let old = [model.put(OLD, a, false), model.put(OLD, b, false)];

        model.run(dup_type).unwrap();
        assert_eq!(
            model.seen,
            vec![
                Seen {
                    depth: 0,
                    old_refs: vec![2, 2]
                };
                2
            ]
        );
        assert_eq!(model.item_refs(OLD), [1, 1]);
        let last_item_release = model.position(Call::ItemRelease(old[1]));
        let first_copy_release = model
            .calls
            .iter()
            .rposition(|c| matches!(c, Call::ReleaseSource(_)))
            .unwrap()
            - 1;
        assert!(last_item_release < first_copy_release);
        assert_eq!(
            model.position(Call::ItemRelease(old[0])) + 1,
            last_item_release
        );
    }
}

/// A source obs_scene_add() refuses (removed): the reference taken for it is
/// released, its copy is NULL, and the NULL is released at the end as the C
/// does.
#[test]
fn failed_add_releases_the_source() {
    for dup_type in [DUP_REFS, DUP_PRIVATE_REFS] {
        let mut model = Model::new();
        let a = model.input();
        let b = model.input();
        model.put(OLD, a, false);
        model.put(OLD, b, false);
        model.sources.get_mut(&a).unwrap().removed = true;
        let (a_refs, b_refs) = (model.refs(a), model.refs(b));

        let new = model.run(dup_type).unwrap();
        assert_eq!(model.sources_of(new), [b]);
        assert_eq!((model.refs(a), model.refs(b)), (a_refs, b_refs + 1));
        let add = model.position(Call::Add(new, a));
        assert_eq!(model.calls[add + 1], Call::ReleaseSource(Some(a)));
        let tail = &model.calls[model.calls.len() - 2..];
        assert_eq!(
            tail,
            [Call::ReleaseSource(None), Call::ReleaseSource(Some(b))]
        );
    }
}

/// obs_source_duplicate() gives NULL: nothing is added and the copy is NULL.
#[test]
fn no_copy_adds_nothing() {
    let mut model = Model::new();
    let a = model.input();
    let b = model.input();
    model.put(OLD, a, false);
    model.put(OLD, b, false);
    model.sources.get_mut(&a).unwrap().no_copy = true;

    let new = model.run(DUP_COPY).unwrap();
    let sources = model.sources_of(new);
    assert_eq!(sources.len(), 1);
    assert_eq!(model.sources[&sources[0]].copy_of, Some(b));
    assert!(
        !model
            .calls
            .iter()
            .any(|c| matches!(c, Call::Add(_, s) if *s == a))
    );
    assert_eq!(
        model.calls[model.calls.len() - 2],
        Call::ReleaseSource(None)
    );
}

/// A group item is copied as a group with the same type, named after the
/// group, and the copy is resized; a public copy of a group keeps its
/// sources, a private copy copies them.
#[test]
fn groups_recurse_with_the_same_type() {
    for dup_type in ALL_TYPES {
        let mut model = Model::new();
        let inner = model.input();
        let (_, group_scene) = model.group(OLD, &[inner]);
        let group_source = model.scenes[&group_scene].source;

        let new = model.run(dup_type).unwrap();
        let sources = model.sources_of(new);
        assert_eq!(sources.len(), 1);
        let new_group = model
            .scenes
            .iter()
            .find(|(_, s)| s.source == sources[0])
            .map(|(&id, _)| id)
            .unwrap();
        let p = private(dup_type);
        assert_eq!(model.count(Call::Create(group_scene, group_source, p)), 1);
        assert_eq!(model.count(Call::GroupScene(group_source)), 1);
        assert!(model.scenes[&new_group].is_group);
        assert_eq!(model.scenes[&new_group].fields, 88);
        assert_eq!(model.count(Call::Resize(new_group)), 1);
        assert_eq!(model.count(Call::Resize(new)), 0);
        let inner_sources = model.sources_of(new_group);
        if dup_type == DUP_PRIVATE_COPY {
            assert_eq!(model.sources[&inner_sources[0]].copy_of, Some(inner));
        } else {
            assert_eq!(inner_sources, [inner]);
        }
        // the group's own scene source is held by the new item only
        assert_eq!(model.refs(sources[0]), 1);
    }
}

/// A public COPY of a group scene itself references its items.
#[test]
fn public_copy_of_a_group_keeps_its_sources() {
    let mut model = Model::new();
    model.scenes.get_mut(&OLD).unwrap().is_group = true;
    let a = model.input();
    model.put(OLD, a, false);

    let new = model.run(DUP_COPY).unwrap();
    assert_eq!(model.sources_of(new), [a]);
    assert_eq!(model.count(Call::Resize(new)), 1);

    let mut model = Model::new();
    model.scenes.get_mut(&OLD).unwrap().is_group = true;
    let a = model.input();
    model.put(OLD, a, false);
    let new = model.run(DUP_PRIVATE_COPY).unwrap();
    assert_eq!(model.sources[&model.sources_of(new)[0]].copy_of, Some(a));
}

/// A group item whose source is no group (obs_group_from_source() gives
/// NULL): the nested call logs the NULL scene and nothing is added.
#[test]
fn group_without_a_scene_adds_nothing() {
    let mut model = Model::new();
    let source = model.input();
    model.put(OLD, source, true);
    let new = model.run(DUP_COPY).unwrap();
    assert!(model.sources_of(new).is_empty());
    assert_eq!(model.count(Call::NullScene), 1);
    assert_eq!(model.count(Call::SourceName(source)), 1);
    assert_eq!(
        model.calls[model.calls.len() - 1],
        Call::ReleaseSource(None)
    );
}

/// The new scene's item of A is removed by a signal handler while B's copy
/// is added: the second A still gets the kept copy, which is alive.
#[test]
fn kept_copy_outlives_its_removed_item() {
    let mut model = Model::new();
    let a = model.input();
    let b = model.input();
    model.put(OLD, a, false);
    model.put(OLD, b, false);
    model.put(OLD, a, false);
    let mut first = None;
    model.hook = Some(Box::new(move |model, item| match first {
        None => first = Some(item),
        Some(f) if model.items[&item].source != model.items[&f].source => {
            let scene = model
                .scenes
                .iter()
                .find(|(_, s)| s.items.contains(&f))
                .map(|(&id, _)| id)
                .unwrap();
            model.remove(scene, f);
        }
        Some(_) => {}
    }));

    let new = model.run(DUP_COPY).unwrap();
    let sources = model.sources_of(new);
    assert_eq!(sources.len(), 2);
    let copy_a = sources[1];
    assert_eq!(model.sources[&copy_a].copy_of, Some(a));
    assert_eq!(model.refs(copy_a), 1);
    assert!(model.calls.contains(&Call::GetRef(copy_a)));
}

/// #7853: a handler removes a new item while it is added or while its data is
/// copied. The item is alive for the copy, and nothing is copied to an item
/// in no scene.
#[test]
fn a_new_item_can_be_removed_by_a_handler() {
    for in_copy in [false, true] {
        for gone in 0..2 {
            let mut model = Model::new();
            let inputs = [model.input(), model.input()];
            for input in inputs {
                model.put(OLD, input, false);
            }
            let mut calls = 0;
            let hook: Hook = Box::new(move |model, item| {
                if calls == gone {
                    let scene = *model
                        .scenes
                        .iter()
                        .find(|(_, s)| s.items.contains(&item))
                        .unwrap()
                        .0;
                    model.remove(scene, item);
                }
                calls += 1;
            });
            if in_copy {
                model.copy_hook = Some(hook);
            } else {
                model.hook = Some(hook);
            }

            let new = model.run(DUP_REFS).unwrap();

            assert_eq!(model.sources_of(new), [inputs[1 - gone]]);
            assert_eq!(model.item_refs(new), [1]);
            assert_eq!(model.item_refs(OLD), [1, 1]);
            // The old item's, the input's own, and the new item's if it is left.
            assert_eq!(model.refs(inputs[gone]), 2);
            assert_eq!(model.refs(inputs[1 - gone]), 3);
            let freed = model.items.values().filter(|i| i.refs == 0).count();
            assert_eq!(freed, 1);
        }
    }
}

/// The C's own obs_scene_duplicate_reuse() answer (the new scene's item at
/// the earlier item's index), through get_child_at_idx(): with every item
/// added it is the earlier copy; with an earlier add refused it names the
/// next item's source.
#[test]
fn reuse_at_index_walks_the_new_scene() {
    let mut model = Model::new();
    model.reuse_at_index = true;
    let a = model.input();
    let b = model.input();
    model.put(OLD, a, false);
    model.put(OLD, b, false);
    model.put(OLD, a, false);
    let new = model.run(DUP_COPY).unwrap();
    let sources = model.sources_of(new);
    assert_eq!(sources[0], sources[2]);

    let mut model = Model::new();
    model.reuse_at_index = true;
    let r = model.input();
    let a = model.input();
    let b = model.input();
    model.put(OLD, r, false);
    model.put(OLD, a, false);
    model.put(OLD, b, false);
    model.put(OLD, a, false);
    model.sources.get_mut(&r).unwrap().removed = true;
    let new = model.run(DUP_REFS).unwrap();
    // REFS never asks; the copy path does
    assert_eq!(model.sources_of(new), [a, b, a]);

    let mut model = Model::new();
    model.reuse_at_index = true;
    let a = model.input();
    let b = model.input();
    let c = model.input();
    model.put(OLD, a, false);
    model.put(OLD, b, false);
    model.put(OLD, c, false);
    model.put(OLD, b, false);
    model.sources.get_mut(&a).unwrap().no_copy = true;
    let new = model.run(DUP_COPY).unwrap();
    let sources = model.sources_of(new);
    // A has no copy, so index 1 of the new scene is C's copy
    assert_eq!(sources.len(), 3);
    assert_eq!(sources[2], sources[1]);
    assert_eq!(model.sources[&sources[1]].copy_of, Some(c));
}

/// The whole call order of a COPY of A, B, A.
#[test]
fn call_order() {
    let mut model = Model::new();
    let a = model.input();
    let b = model.input();
    let i0 = model.put(OLD, a, false);
    let i1 = model.put(OLD, b, false);
    let i2 = model.put(OLD, a, false);
    let new = model.run(DUP_COPY).unwrap();
    let sources = model.sources_of(new);
    let (ca, cb) = (sources[0], sources[1]);
    let items = model.scenes[&new].items.clone();
    let new_source = model.scenes[&new].source;
    assert_eq!(new_source, model.scenes[&new].source);
    assert_eq!(
        model.calls,
        [
            Call::Lock(OLD),
            Call::First(OLD),
            Call::ItemAddref(i0),
            Call::Next(i0),
            Call::ItemAddref(i1),
            Call::Next(i1),
            Call::ItemAddref(i2),
            Call::Next(i2),
            Call::Unlock(OLD),
            Call::Create(OLD, GIVEN, false),
            Call::CopyFields(new, OLD),
            Call::CopyFilters(new, OLD),
            Call::CopySettings(new, OLD),
            Call::IsGroup(OLD),
            // A
            Call::ItemIsGroup(i0),
            Call::ItemSource(i0),
            Call::SourceName(a),
            Call::DuplicateSource(a, Some(a), false),
            Call::Add(new, ca),
            Call::InScene(items[0], new),
            Call::CopyItemData(items[0], i0),
            Call::ItemRelease(items[0]),
            Call::GetRef(ca),
            Call::ReleaseSource(Some(ca)),
            // B
            Call::ItemIsGroup(i1),
            Call::ItemSource(i1),
            Call::ItemSource(i0),
            Call::SourceName(b),
            Call::DuplicateSource(b, Some(b), false),
            Call::Add(new, cb),
            Call::InScene(items[1], new),
            Call::CopyItemData(items[1], i1),
            Call::ItemRelease(items[1]),
            Call::GetRef(cb),
            Call::ReleaseSource(Some(cb)),
            // A again: the first item's copy
            Call::ItemIsGroup(i2),
            Call::ItemSource(i2),
            Call::ItemSource(i0),
            Call::GetRef(ca),
            Call::Add(new, ca),
            Call::InScene(items[2], new),
            Call::CopyItemData(items[2], i2),
            Call::ItemRelease(items[2]),
            Call::GetRef(ca),
            Call::ReleaseSource(Some(ca)),
            Call::ItemRelease(i0),
            Call::ItemRelease(i1),
            Call::ItemRelease(i2),
            Call::IsGroup(new),
            Call::ReleaseSource(Some(ca)),
            Call::ReleaseSource(Some(cb)),
            Call::ReleaseSource(Some(ca)),
        ]
    );
}
