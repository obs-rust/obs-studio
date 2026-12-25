//! Tier 1 mirrors test_scene_add_internal.c through the safe core. The model
//! has scenes with a source, a privacy flag, a coordinate mode, an id
//! counter, dimensions and an item list; sources with a reference count, a
//! removed flag, audio, a kind and the scene sources that refuse them (the
//! add would recurse); items with every field the add writes. Every read and
//! call is logged in order, with the lock held at the time. The real
//! allocation, mutex, signals and hotkeys stay Tier 2 and Tier 3.

use obs_scene::add_internal::{AddInternal, add_internal};
use proptest::prelude::*;

#[derive(Clone, Debug, PartialEq)]
enum Call {
    Now,
    GetRef(Option<usize>),
    LogNull,
    Removed(usize),
    LogRemoved,
    MutexInit,
    LogMutex,
    SceneSource(usize),
    AddChild(usize, usize),
    LogRecursion,
    MutexDestroy,
    Release(usize),
    NextId(usize, usize),
    Alloc(usize, usize, i64),
    Kind(usize),
    SetKind(usize, bool, bool),
    SceneAbsolute(usize),
    SetAbsolute(usize, bool),
    Dimensions(usize),
    SetScaleRef(usize, f32, f32),
    PosFromAbsolute(usize),
    HasAudio(usize),
    SetVisible(usize, bool),
    PushShow(usize, u64),
    Lock(usize),
    Unlock(usize),
    First(usize),
    Parent(usize),
    SetFirst(usize, usize),
    Next(usize),
    SetNext(usize, Option<usize>),
    SetPrev(usize, Option<usize>),
    Private(usize),
    Name(usize),
    InitHotkeys(usize, usize, usize),
    ConnectRename(usize, usize),
}
use Call::*;

#[derive(Clone, Debug, Default)]
struct SceneM {
    source: usize,
    private: bool,
    absolute: bool,
    id_counter: i64,
    first: Option<usize>,
    dims: (f32, f32),
    locked: bool,
}

#[derive(Clone, Debug, Default)]
struct SourceM {
    refs: i64,
    removed: bool,
    audio: bool,
    kind: (bool, bool),
    /// Scene sources that refuse this one as an active child.
    refused_by: Vec<usize>,
    /// Scene sources that hold it as an active child.
    parents: Vec<usize>,
}

/// The scene of an item in no scene.
const GONE: usize = usize::MAX;

#[derive(Clone, Debug, Default, PartialEq)]
struct ItemM {
    scene: usize,
    source: usize,
    id: i64,
    is_group: bool,
    is_scene: bool,
    absolute: Option<bool>,
    scale_ref: Option<(f32, f32)>,
    relative_pos: bool,
    visible: Option<bool>,
    actions: Vec<u64>,
    next: Option<usize>,
    prev: Option<usize>,
    hotkeys: Option<usize>,
    renames: bool,
    refs: u32,
}

#[derive(Clone, Debug, Default)]
struct Model {
    scenes: Vec<SceneM>,
    sources: Vec<SourceM>,
    items: Vec<ItemM>,
    mutex_fails: bool,
    mutexes: i64,
    clock: u64,
    calls: Vec<Call>,
    /// Calls on the list made without the scene's full lock.
    unlocked_list_calls: usize,
}

impl Model {
    fn new(scenes: usize, sources: usize) -> Self {
        Model {
            scenes: (0..scenes)
                .map(|s| SceneM {
                    source: 100 + s,
                    dims: (1920.0 + s as f32, 1080.0),
                    ..SceneM::default()
                })
                .collect(),
            sources: (0..sources)
                .map(|_| SourceM {
                    refs: 1,
                    ..SourceM::default()
                })
                .collect(),
            clock: 7_000,
            ..Model::default()
        }
    }

    /// An item already in `scene`, linked at the end by hand.
    fn seed(&mut self, scene: usize, source: usize) -> usize {
        let idx = self.items.len();
        self.items.push(ItemM {
            scene,
            source,
            ..ItemM::default()
        });
        match self.order(scene).last().copied() {
            Some(last) => {
                self.items[last].next = Some(idx);
                self.items[idx].prev = Some(last);
            }
            None => self.scenes[scene].first = Some(idx),
        }
        idx
    }

    fn order(&self, scene: usize) -> Vec<usize> {
        let mut out = Vec::new();
        let mut cur = self.scenes[scene].first;
        while let Some(i) = cur {
            out.push(i);
            cur = self.items[i].next;
        }
        out
    }

    /// Every prev link matches the next links.
    fn assert_links(&self, scene: usize) {
        let order = self.order(scene);
        for (k, &i) in order.iter().enumerate() {
            let prev = if k == 0 { None } else { Some(order[k - 1]) };
            assert_eq!(self.items[i].prev, prev, "prev of {i}");
        }
    }

    fn list(&mut self, scene: usize) {
        if !self.scenes[scene].locked {
            self.unlocked_list_calls += 1;
        }
    }

    fn scene_of_item(&self, item: usize) -> usize {
        self.items[item].scene
    }
}

impl AddInternal for Model {
    type Scene = usize;
    type Source = Option<usize>;
    type Item = usize;
    type Name = usize;

    fn now(&mut self) -> u64 {
        self.calls.push(Now);
        self.clock += 1;
        self.clock
    }

    fn source_get_ref(&mut self, source: Option<usize>) -> Option<Option<usize>> {
        self.calls.push(GetRef(source));
        let s = source?;
        if self.sources[s].refs == 0 {
            return None;
        }
        self.sources[s].refs += 1;
        Some(Some(s))
    }

    fn log_null_source(&mut self) {
        self.calls.push(LogNull);
    }

    fn source_removed(&mut self, source: Option<usize>) -> bool {
        let s = source.unwrap();
        self.calls.push(Removed(s));
        self.sources[s].removed
    }

    fn log_removed_source(&mut self) {
        self.calls.push(LogRemoved);
    }

    fn mutex_init(&mut self) -> bool {
        self.calls.push(MutexInit);
        if self.mutex_fails {
            return false;
        }
        self.mutexes += 1;
        true
    }

    fn log_mutex_failed(&mut self) {
        self.calls.push(LogMutex);
    }

    fn scene_source(&mut self, scene: usize) -> Option<usize> {
        self.calls.push(SceneSource(scene));
        Some(self.scenes[scene].source)
    }

    fn add_active_child(&mut self, parent: Option<usize>, child: Option<usize>) -> bool {
        let (p, c) = (parent.unwrap(), child.unwrap());
        self.calls.push(AddChild(p, c));
        if self.sources[c].refused_by.contains(&p) {
            return false;
        }
        self.sources[c].parents.push(p);
        true
    }

    fn log_recursion(&mut self) {
        self.calls.push(LogRecursion);
    }

    fn mutex_destroy(&mut self) {
        self.calls.push(MutexDestroy);
        self.mutexes -= 1;
    }

    fn source_release(&mut self, source: Option<usize>) {
        let s = source.unwrap();
        self.calls.push(Release(s));
        self.sources[s].refs -= 1;
    }

    fn assign_next_id(&mut self, scene: usize, item: usize) {
        self.calls.push(NextId(scene, item));
        assert!(self.scenes[scene].locked, "the id is taken unlocked");
        self.scenes[scene].id_counter += 1;
        self.items[item].id = self.scenes[scene].id_counter;
    }

    fn item_alloc(&mut self, scene: usize, source: Option<usize>, id: i64) -> usize {
        let s = source.unwrap();
        self.calls.push(Alloc(scene, s, id));
        self.items.push(ItemM {
            scene,
            source: s,
            id,
            // The scene's, and the caller's.
            refs: 2,
            ..ItemM::default()
        });
        self.items.len() - 1
    }

    fn source_kind(&mut self, source: Option<usize>) -> (bool, bool) {
        let s = source.unwrap();
        self.calls.push(Kind(s));
        self.sources[s].kind
    }

    fn set_kind(&mut self, item: usize, is_group: bool, is_scene: bool) {
        self.calls.push(SetKind(item, is_group, is_scene));
        self.items[item].is_group = is_group;
        self.items[item].is_scene = is_scene;
    }

    fn scene_absolute(&mut self, scene: usize) -> bool {
        self.calls.push(SceneAbsolute(scene));
        self.scenes[scene].absolute
    }

    fn set_absolute(&mut self, item: usize, absolute: bool) {
        self.calls.push(SetAbsolute(item, absolute));
        self.items[item].absolute = Some(absolute);
    }

    fn scene_dimensions(&mut self, item: usize) -> (f32, f32) {
        self.calls.push(Dimensions(item));
        let scene = self.scene_of_item(item);
        self.scenes[scene].dims
    }

    fn set_scale_ref(&mut self, item: usize, x: f32, y: f32) {
        self.calls.push(SetScaleRef(item, x, y));
        self.items[item].scale_ref = Some((x, y));
    }

    fn pos_from_absolute(&mut self, item: usize) {
        self.calls.push(PosFromAbsolute(item));
        assert!(
            self.items[item].absolute.is_some(),
            "the mode is set before the conversion reads it"
        );
        self.items[item].relative_pos = true;
    }

    fn source_has_audio(&mut self, source: Option<usize>) -> bool {
        let s = source.unwrap();
        self.calls.push(HasAudio(s));
        self.sources[s].audio
    }

    fn set_visible(&mut self, item: usize, visible: bool) {
        self.calls.push(SetVisible(item, visible));
        self.items[item].visible = Some(visible);
    }

    fn push_show_action(&mut self, item: usize, timestamp: u64) {
        self.calls.push(PushShow(item, timestamp));
        self.items[item].actions.push(timestamp);
    }

    fn full_lock(&mut self, scene: usize) {
        self.calls.push(Lock(scene));
        assert!(!self.scenes[scene].locked);
        self.scenes[scene].locked = true;
    }

    fn full_unlock(&mut self, scene: usize) {
        self.calls.push(Unlock(scene));
        assert!(self.scenes[scene].locked);
        self.scenes[scene].locked = false;
    }

    fn parent(&mut self, item: usize) -> Option<usize> {
        self.calls.push(Parent(item));
        let scene = self.items[item].scene;
        assert!(self.scenes.iter().any(|s| s.locked), "read unlocked");
        (scene != GONE).then_some(scene)
    }

    fn first_item(&mut self, scene: usize) -> Option<usize> {
        self.calls.push(First(scene));
        self.list(scene);
        self.scenes[scene].first
    }

    fn set_first_item(&mut self, scene: usize, item: usize) {
        self.calls.push(SetFirst(scene, item));
        self.list(scene);
        self.scenes[scene].first = Some(item);
    }

    fn next(&mut self, item: usize) -> Option<usize> {
        self.calls.push(Next(item));
        self.list(self.items[item].scene);
        self.items[item].next
    }

    fn set_next(&mut self, item: usize, next: Option<usize>) {
        self.calls.push(SetNext(item, next));
        self.list(self.items[item].scene);
        self.items[item].next = next;
    }

    fn set_prev(&mut self, item: usize, prev: Option<usize>) {
        self.calls.push(SetPrev(item, prev));
        self.list(self.items[item].scene);
        self.items[item].prev = prev;
    }

    fn scene_private(&mut self, scene: usize) -> bool {
        self.calls.push(Private(scene));
        self.scenes[scene].private
    }

    fn source_name(&mut self, source: Option<usize>) -> usize {
        let s = source.unwrap();
        self.calls.push(Name(s));
        s
    }

    fn init_hotkeys(&mut self, scene: usize, item: usize, name: usize) {
        self.calls.push(InitHotkeys(scene, item, name));
        self.items[item].hotkeys = Some(name);
    }

    fn connect_rename(&mut self, source: Option<usize>, item: usize) {
        let s = source.unwrap();
        self.calls.push(ConnectRename(s, item));
        self.items[item].renames = true;
    }
}

/// The calls of a successful add of `source` (item `item`, id `id`, 0 for the
/// next one) into an empty, public, relative scene 0 without audio, up to the
/// lock: the exact order.
fn success_head(item: usize, source: usize, id: i64) -> Vec<Call> {
    vec![
        Now,
        GetRef(Some(source)),
        Removed(source),
        MutexInit,
        SceneSource(0),
        AddChild(100, source),
        Alloc(0, source, id),
        Kind(source),
        SetKind(item, false, false),
        SceneAbsolute(0),
        SetAbsolute(item, false),
        Dimensions(item),
        SetScaleRef(item, 1920.0, 1080.0),
        PosFromAbsolute(item),
        HasAudio(source),
        SetVisible(item, true),
    ]
}

#[test]
fn null_scene_answers_null_after_the_time() {
    let mut m = Model::new(1, 1);
    assert_eq!(add_internal(&mut m, None, Some(0), None, 0), None);
    assert_eq!(m.calls, vec![Now]);
    assert_eq!(m.sources[0].refs, 1);
}

#[test]
fn null_source_logs_an_error() {
    let mut m = Model::new(1, 1);
    assert_eq!(add_internal(&mut m, Some(0), None, None, 0), None);
    assert_eq!(m.calls, vec![Now, GetRef(None), LogNull]);
}

#[test]
fn a_source_with_no_reference_left_logs_an_error() {
    let mut m = Model::new(1, 1);
    m.sources[0].refs = 0;
    assert_eq!(add_internal(&mut m, Some(0), Some(0), None, 0), None);
    assert_eq!(m.calls, vec![Now, GetRef(Some(0)), LogNull]);
}

#[test]
fn a_removed_source_is_refused_and_released() {
    let mut m = Model::new(1, 1);
    m.sources[0].removed = true;
    assert_eq!(add_internal(&mut m, Some(0), Some(0), None, 0), None);
    assert_eq!(
        m.calls,
        vec![Now, GetRef(Some(0)), Removed(0), LogRemoved, Release(0)]
    );
    assert_eq!(m.sources[0].refs, 1);
    assert_eq!(m.mutexes, 0);
}

#[test]
fn a_failed_mutex_is_refused_and_released() {
    let mut m = Model::new(1, 1);
    m.mutex_fails = true;
    assert_eq!(add_internal(&mut m, Some(0), Some(0), None, 0), None);
    assert_eq!(
        m.calls,
        vec![
            Now,
            GetRef(Some(0)),
            Removed(0),
            MutexInit,
            LogMutex,
            Release(0)
        ]
    );
    assert_eq!(m.sources[0].refs, 1);
}

#[test]
fn a_recursive_add_destroys_the_mutex_and_releases() {
    let mut m = Model::new(1, 1);
    m.sources[0].refused_by.push(100);
    assert_eq!(add_internal(&mut m, Some(0), Some(0), None, 0), None);
    assert_eq!(
        m.calls,
        vec![
            Now,
            GetRef(Some(0)),
            Removed(0),
            MutexInit,
            SceneSource(0),
            AddChild(100, 0),
            LogRecursion,
            MutexDestroy,
            Release(0)
        ]
    );
    assert_eq!(m.sources[0].refs, 1);
    assert_eq!(m.mutexes, 0);
    assert_eq!(m.scenes[0].id_counter, 0, "no id is used");
    assert!(m.items.is_empty());
}

#[test]
fn first_item_of_an_empty_scene_in_exact_order() {
    let mut m = Model::new(1, 1);
    assert_eq!(add_internal(&mut m, Some(0), Some(0), None, 0), Some(0));
    let mut want = success_head(0, 0, 0);
    want.extend([
        Lock(0),
        NextId(0, 0),
        First(0),
        SetFirst(0, 0),
        Unlock(0),
        Private(0),
        Name(0),
        InitHotkeys(0, 0, 0),
        ConnectRename(0, 0),
    ]);
    assert_eq!(m.calls, want);
    assert_eq!(m.sources[0].refs, 2, "the item holds the reference");
    assert_eq!(m.sources[0].parents, vec![100]);
    assert_eq!(m.mutexes, 1);
    assert_eq!(m.unlocked_list_calls, 0);
    assert_eq!(m.order(0), vec![0]);
    let item = &m.items[0];
    assert_eq!(item.id, 1);
    assert_eq!(item.visible, Some(true));
    assert!(item.actions.is_empty());
    assert_eq!(item.hotkeys, Some(0));
    assert!(item.renames);
}

#[test]
fn appends_after_the_last_item() {
    let mut m = Model::new(1, 4);
    for s in 0..3 {
        m.seed(0, s);
    }
    m.scenes[0].id_counter = 3;
    assert_eq!(add_internal(&mut m, Some(0), Some(3), None, 0), Some(3));
    let tail: Vec<Call> = m
        .calls
        .iter()
        .skip_while(|c| **c != Lock(0))
        .cloned()
        .collect();
    assert_eq!(
        tail,
        vec![
            Lock(0),
            NextId(0, 3),
            First(0),
            Next(0),
            Next(1),
            Next(2),
            SetNext(2, Some(3)),
            SetPrev(3, Some(2)),
            Unlock(0),
            Private(0),
            Name(3),
            InitHotkeys(0, 3, 3),
            ConnectRename(3, 3),
        ]
    );
    assert_eq!(m.order(0), vec![0, 1, 2, 3]);
    assert_eq!(m.items[3].id, 4);
    m.assert_links(0);
}

#[test]
fn inserts_right_after_an_item_in_the_middle() {
    let mut m = Model::new(1, 4);
    for s in 0..3 {
        m.seed(0, s);
    }
    assert_eq!(add_internal(&mut m, Some(0), Some(3), Some(0), 0), Some(3));
    let tail: Vec<Call> = m
        .calls
        .iter()
        .skip_while(|c| **c != Lock(0))
        .take_while(|c| **c != Unlock(0))
        .cloned()
        .collect();
    assert_eq!(
        tail,
        vec![
            Lock(0),
            NextId(0, 3),
            Parent(0),
            Next(0),
            SetPrev(1, Some(3)),
            Next(0),
            SetNext(3, Some(1)),
            SetPrev(3, Some(0)),
            SetNext(0, Some(3)),
        ]
    );
    assert_eq!(m.order(0), vec![0, 3, 1, 2]);
    m.assert_links(0);
}

#[test]
fn inserts_after_the_last_item() {
    let mut m = Model::new(1, 3);
    m.seed(0, 0);
    m.seed(0, 1);
    assert_eq!(add_internal(&mut m, Some(0), Some(2), Some(1), 0), Some(2));
    let tail: Vec<Call> = m
        .calls
        .iter()
        .skip_while(|c| **c != Lock(0))
        .take_while(|c| **c != Unlock(0))
        .cloned()
        .collect();
    assert_eq!(
        tail,
        vec![
            Lock(0),
            NextId(0, 2),
            Parent(1),
            Next(1),
            Next(1),
            SetNext(2, None),
            SetPrev(2, Some(1)),
            SetNext(1, Some(2)),
        ]
    );
    assert_eq!(m.order(0), vec![0, 1, 2]);
    m.assert_links(0);
}

#[test]
fn a_given_id_is_kept_and_the_counter_untouched() {
    let mut m = Model::new(1, 1);
    m.scenes[0].id_counter = 5;
    assert_eq!(add_internal(&mut m, Some(0), Some(0), None, 42), Some(0));
    assert!(!m.calls.iter().any(|c| matches!(c, NextId(..))));
    assert_eq!(m.items[0].id, 42);
    assert_eq!(m.scenes[0].id_counter, 5);
    assert_eq!(m.calls[..16], success_head(0, 0, 42)[..]);
}

#[test]
fn a_negative_id_is_kept_too() {
    let mut m = Model::new(1, 1);
    assert_eq!(add_internal(&mut m, Some(0), Some(0), None, -3), Some(0));
    assert_eq!(m.items[0].id, -3);
    assert_eq!(m.scenes[0].id_counter, 0);
}

#[test]
fn ids_count_up_per_scene() {
    let mut m = Model::new(2, 3);
    add_internal(&mut m, Some(0), Some(0), None, 0);
    add_internal(&mut m, Some(1), Some(1), None, 0);
    add_internal(&mut m, Some(0), Some(2), None, 0);
    let ids: Vec<i64> = m.items.iter().map(|i| i.id).collect();
    assert_eq!(ids, vec![1, 1, 2]);
}

#[test]
fn an_audio_source_starts_hidden_with_a_show_at_the_first_time() {
    let mut m = Model::new(1, 1);
    m.sources[0].audio = true;
    assert_eq!(add_internal(&mut m, Some(0), Some(0), None, 0), Some(0));
    let k = m.calls.iter().position(|c| *c == HasAudio(0)).unwrap();
    assert_eq!(
        m.calls[k + 1..k + 3],
        [SetVisible(0, false), PushShow(0, 7_001)]
    );
    assert_eq!(m.calls[k + 3], Lock(0));
    assert_eq!(m.items[0].visible, Some(false));
    assert_eq!(m.items[0].actions, vec![7_001]);
}

#[test]
fn an_absolute_scene_skips_the_conversion() {
    let mut m = Model::new(1, 1);
    m.scenes[0].absolute = true;
    add_internal(&mut m, Some(0), Some(0), None, 0);
    assert!(!m.calls.contains(&PosFromAbsolute(0)));
    assert_eq!(m.items[0].absolute, Some(true));
    let k = m
        .calls
        .iter()
        .position(|c| *c == SetScaleRef(0, 1920.0, 1080.0))
        .unwrap();
    assert_eq!(m.calls[k + 1], HasAudio(0));
}

#[test]
fn the_kind_comes_from_the_source() {
    for kind in [(true, false), (false, true), (false, false)] {
        let mut m = Model::new(1, 1);
        m.sources[0].kind = kind;
        add_internal(&mut m, Some(0), Some(0), None, 0);
        assert!(m.calls.contains(&SetKind(0, kind.0, kind.1)));
        assert_eq!((m.items[0].is_group, m.items[0].is_scene), kind);
    }
}

#[test]
fn a_private_scene_registers_no_hotkeys_but_connects() {
    let mut m = Model::new(1, 1);
    m.scenes[0].private = true;
    add_internal(&mut m, Some(0), Some(0), None, 0);
    let tail: Vec<Call> = m
        .calls
        .iter()
        .skip_while(|c| **c != Unlock(0))
        .cloned()
        .collect();
    assert_eq!(tail, vec![Unlock(0), Private(0), ConnectRename(0, 0)]);
    assert_eq!(m.items[0].hotkeys, None);
}

proptest! {
    #[test]
    fn any_add_keeps_the_list_and_the_references(
        seeded in 0usize..5,
        after in proptest::option::of(0usize..5),
        id in prop_oneof![Just(0i64), -5i64..50],
        removed in any::<bool>(),
        mutex_fails in any::<bool>(),
        refused in any::<bool>(),
        audio in any::<bool>(),
        absolute in any::<bool>(),
        private in any::<bool>(),
        null_scene in any::<bool>(),
        null_source in any::<bool>(),
    ) {
        let mut m = Model::new(1, 6);
        for s in 0..seeded {
            m.seed(0, s);
        }
        m.scenes[0].id_counter = seeded as i64;
        m.scenes[0].absolute = absolute;
        m.scenes[0].private = private;
        m.mutex_fails = mutex_fails;
        let src = 5;
        m.sources[src].removed = removed;
        m.sources[src].audio = audio;
        if refused {
            m.sources[src].refused_by.push(100);
        }
        let after = after.filter(|a| *a < seeded);
        let before = m.order(0);
        let scene = (!null_scene).then_some(0);
        let source = (!null_source).then_some(src);
        let got = add_internal(&mut m, scene, source, after, id);

        let ok = !null_scene && !null_source && !removed && !mutex_fails && !refused;
        prop_assert_eq!(got.is_some(), ok);
        prop_assert_eq!(m.calls[0].clone(), Now);
        prop_assert_eq!(m.unlocked_list_calls, 0);
        prop_assert!(!m.scenes[0].locked);
        m.assert_links(0);
        if let Some(item) = got {
            prop_assert_eq!(m.sources[src].refs, 2);
            prop_assert_eq!(m.mutexes, 1);
            let mut want = before.clone();
            let at = after.map_or(want.len(), |a| want.iter().position(|x| *x == a).unwrap() + 1);
            want.insert(at, item);
            prop_assert_eq!(m.order(0), want);
            let it = &m.items[item];
            prop_assert_eq!(it.id, if id != 0 { id } else { seeded as i64 + 1 });
            prop_assert_eq!(it.visible, Some(!audio));
            prop_assert_eq!(it.actions.len(), usize::from(audio));
            prop_assert_eq!(it.relative_pos, !absolute);
            prop_assert_eq!(it.hotkeys.is_some(), !private);
            prop_assert!(it.renames);
        } else {
            prop_assert_eq!(m.sources[src].refs, 1);
            prop_assert_eq!(m.mutexes, 0);
            prop_assert_eq!(m.order(0), before);
            prop_assert_eq!(m.items.len(), seeded);
            prop_assert_eq!(m.scenes[0].id_counter, seeded as i64);
        }
    }
}

/// #7739: `insert_after` left the scene, or went to another one, before the
/// lock was free. The new item goes to the end of its own scene.
#[test]
fn an_insert_point_that_left_the_scene_is_not_used() {
    for scene in [GONE, 1] {
        let mut m = Model::new(2, 3);
        m.seed(0, 0);
        m.seed(0, 1);
        m.items.push(ItemM {
            scene,
            source: 1,
            ..ItemM::default()
        });
        assert_eq!(add_internal(&mut m, Some(0), Some(2), Some(2), 0), Some(3));
        assert_eq!(m.order(0), vec![0, 1, 3]);
        assert_eq!((m.items[2].next, m.items[2].prev), (None, None));
        m.assert_links(0);
    }
}
