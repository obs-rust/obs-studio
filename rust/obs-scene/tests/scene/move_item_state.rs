//! Tier 1 mirrors test_scene_move_item_state.c (and the move cases of
//! test_scene_reorder_items2.c and test_group_active_refs.c) through the
//! safe core. The model has scenes that own a source, items with a source,
//! an active count and a hotkey pair, sources with show and activate counts
//! and a hotkey registry with bindings. Every read and call is logged in
//! order. The real scenes, `obs_source_add_active_child()` and the hotkey
//! system stay Tier 2 and Tier 3.

use core::ffi::c_long;
use obs_scene::move_item_state::{MoveItemState, move_active_child, move_hotkeys};
use proptest::prelude::*;
use std::collections::BTreeMap;

#[derive(Clone, Debug, PartialEq, Eq)]
enum Call {
    ActiveRefs(usize),
    SceneSource(usize),
    ItemSource(usize),
    Add(usize, usize),
    Remove(usize, usize),
    Pair(usize),
    Save(usize),
    Unregister(usize),
    Name(usize),
    Init(usize, usize, usize),
    Load(usize, Option<usize>, Option<usize>),
    Release(Option<usize>),
}
use Call::*;

/// A source's counts: (show, activate).
type Counts = (c_long, c_long);

/// A pair's two bindings (or a saved array's one).
type Bindings = (Option<usize>, Option<usize>);

#[derive(Clone, Debug, Default)]
struct Model {
    scene_source: Vec<usize>,
    item_source: Vec<usize>,
    item_active: Vec<c_long>,
    item_pair: Vec<usize>,
    counts: Vec<Counts>,
    /// Lowest count each source reached during the calls.
    lowest: Vec<Counts>,
    /// Registered pairs: id -> (owner scene, bindings).
    pairs: BTreeMap<usize, (usize, Bindings)>,
    next_pair: usize,
    /// Arrays handed out by a save and not released yet.
    live_arrays: Vec<usize>,
    next_array: usize,
    calls: Vec<Call>,
}

impl Model {
    fn new(scenes: usize, sources: usize) -> Self {
        Model {
            scene_source: (0..scenes).collect(),
            counts: vec![(0, 0); sources],
            lowest: vec![(0, 0); sources],
            next_pair: 100,
            next_array: 1000,
            ..Model::default()
        }
    }

    fn add_item(&mut self, source: usize, active: c_long, owner: usize) -> usize {
        self.item_source.push(source);
        self.item_active.push(active);
        let pair = self.register(owner, (None, None));
        self.item_pair.push(pair);
        self.item_source.len() - 1
    }

    fn register(&mut self, owner: usize, bindings: Bindings) -> usize {
        let id = self.next_pair;
        self.next_pair += 1;
        self.pairs.insert(id, (owner, bindings));
        id
    }

    fn reset_lowest(&mut self) {
        self.lowest = self.counts.clone();
    }

    fn note(&mut self, source: usize) {
        let (s, a) = self.counts[source];
        let low = &mut self.lowest[source];
        low.0 = low.0.min(s);
        low.1 = low.1.min(a);
    }
}

impl MoveItemState for Model {
    type Scene = usize;
    type Item = usize;
    type Source = usize;
    type Pair = usize;
    type Array = Option<usize>;
    type Name = usize;

    fn active_refs(&mut self, item: usize) -> c_long {
        self.calls.push(ActiveRefs(item));
        self.item_active[item]
    }

    fn scene_source(&mut self, scene: usize) -> usize {
        self.calls.push(SceneSource(scene));
        self.scene_source[scene]
    }

    fn item_source(&mut self, item: usize) -> usize {
        self.calls.push(ItemSource(item));
        self.item_source[item]
    }

    /// The parent's counts flow into the child: one show per parent show,
    /// an activation for each of the parent's activations.
    fn add_active_child(&mut self, parent: usize, child: usize) {
        self.calls.push(Add(parent, child));
        let (s, a) = self.counts[parent];
        self.counts[child].0 += s;
        self.counts[child].1 += a;
        self.note(child);
    }

    fn remove_active_child(&mut self, parent: usize, child: usize) {
        self.calls.push(Remove(parent, child));
        let (s, a) = self.counts[parent];
        self.counts[child].0 -= s;
        self.counts[child].1 -= a;
        self.note(child);
    }

    fn toggle_visibility(&mut self, item: usize) -> usize {
        self.calls.push(Pair(item));
        self.item_pair[item]
    }

    fn pair_save(&mut self, pair: usize) -> (Option<usize>, Option<usize>) {
        self.calls.push(Save(pair));
        let Some(&(_, bindings)) = self.pairs.get(&pair) else {
            return (None, None);
        };
        let mut copy = |b: Option<usize>| {
            b.map(|_| {
                let id = self.next_array;
                self.next_array += 1;
                self.live_arrays.push(id);
                id
            })
        };
        let first = copy(bindings.0);
        let second = copy(bindings.1);
        // The arrays carry the bindings they were saved from.
        if let Some(id) = first {
            self.pairs.insert(id, (usize::MAX, (bindings.0, None)));
        }
        if let Some(id) = second {
            self.pairs.insert(id, (usize::MAX, (bindings.1, None)));
        }
        (first, second)
    }

    fn pair_unregister(&mut self, pair: usize) {
        self.calls.push(Unregister(pair));
        self.pairs.remove(&pair);
    }

    fn source_name(&mut self, source: usize) -> usize {
        self.calls.push(Name(source));
        source
    }

    fn init_hotkeys(&mut self, parent: usize, item: usize, name: usize) {
        self.calls.push(Init(parent, item, name));
        let pair = self.register(parent, (None, None));
        self.item_pair[item] = pair;
    }

    fn pair_load(&mut self, pair: usize, data0: Option<usize>, data1: Option<usize>) {
        self.calls.push(Load(pair, data0, data1));
        let binding = |m: &Model, a: Option<usize>| a.and_then(|id| m.pairs.get(&id)?.1.0);
        let loaded = (binding(self, data0), binding(self, data1));
        if let Some(entry) = self.pairs.get_mut(&pair) {
            entry.1 = loaded;
        }
    }

    fn array_release(&mut self, array: Option<usize>) {
        self.calls.push(Release(array));
        if let Some(id) = array {
            self.live_arrays.retain(|&a| a != id);
            self.pairs.remove(&id);
        }
    }
}

/// Scenes 0 (the scene) and 1 (the group's), sources 0 and 1 their own and
/// 2 the input; the scene active once and shown once more, so the group's
/// source and a visible item's input count (2, 1).
fn showing() -> Model {
    let mut m = Model::new(2, 3);
    m.counts = vec![(2, 1), (2, 1), (2, 1)];
    m.reset_lowest();
    m
}

#[test]
fn visible_item_keeps_its_counts_into_a_group() {
    let mut m = showing();
    let item = m.add_item(2, 1, 0);
    m.calls.clear();
    move_active_child(&mut m, Some(0), Some(1), item);
    assert_eq!(m.counts[2], (2, 1));
    // Added before removed: the input never dropped below where it was.
    assert_eq!(m.lowest[2], (2, 1));
    assert_eq!(
        m.calls,
        vec![
            ActiveRefs(item),
            SceneSource(1),
            ItemSource(item),
            Add(1, 2),
            SceneSource(0),
            ItemSource(item),
            Remove(0, 2),
        ]
    );
}

#[test]
fn visible_item_keeps_its_counts_out_of_a_group() {
    let mut m = showing();
    let item = m.add_item(2, 1, 1);
    move_active_child(&mut m, Some(1), Some(0), item);
    assert_eq!(m.counts[2], (2, 1));
    assert_eq!(m.lowest[2], (2, 1));
}

#[test]
fn hidden_item_moves_without_counts() {
    let mut m = Model::new(2, 3);
    m.counts = vec![(2, 1), (2, 1), (0, 0)];
    let item = m.add_item(2, 0, 0);
    m.calls.clear();
    move_active_child(&mut m, Some(0), Some(1), item);
    assert_eq!(m.counts[2], (0, 0));
    assert_eq!(m.calls, vec![ActiveRefs(item)]);
}

#[test]
fn same_scene_reads_nothing() {
    let mut m = showing();
    let item = m.add_item(2, 1, 1);
    m.calls.clear();
    move_active_child(&mut m, Some(1), Some(1), item);
    assert!(m.calls.is_empty(), "{:?}", m.calls);
    assert_eq!(m.counts[2], (2, 1));
}

#[test]
fn a_missing_scene_side_is_skipped() {
    let mut m = showing();
    let item = m.add_item(2, 1, 0);
    m.calls.clear();
    move_active_child(&mut m, None, Some(1), item);
    assert_eq!(
        m.calls,
        vec![
            ActiveRefs(item),
            SceneSource(1),
            ItemSource(item),
            Add(1, 2)
        ]
    );
    assert_eq!(m.counts[2], (4, 2));

    m.calls.clear();
    move_active_child(&mut m, Some(1), None, item);
    assert_eq!(
        m.calls,
        vec![
            ActiveRefs(item),
            SceneSource(1),
            ItemSource(item),
            Remove(1, 2)
        ]
    );
    assert_eq!(m.counts[2], (2, 1));

    m.calls.clear();
    move_active_child(&mut m, None, None, item);
    assert!(m.calls.is_empty());
}

/// The pair is saved and unregistered, registered again under the new
/// scene, loaded with both saved bindings, and both arrays released.
#[test]
fn hotkeys_follow_the_item() {
    let mut m = Model::new(2, 3);
    let item = m.add_item(2, 1, 0);
    let old = m.item_pair[item];
    m.pairs.insert(old, (0, (Some(7), Some(8))));
    m.calls.clear();

    move_hotkeys(&mut m, 1, item);

    let new = m.item_pair[item];
    assert_ne!(new, old);
    assert!(!m.pairs.contains_key(&old));
    assert_eq!(m.pairs.get(&new), Some(&(1, (Some(7), Some(8)))));
    assert!(m.live_arrays.is_empty());
    let (a0, a1) = (Some(1000), Some(1001));
    assert_eq!(
        m.calls,
        vec![
            Pair(item),
            Save(old),
            Pair(item),
            Unregister(old),
            ItemSource(item),
            Name(2),
            Init(1, item, 2),
            Pair(item),
            Load(new, a0, a1),
            Release(a0),
            Release(a1),
        ]
    );
}

/// No bindings: the save gives NULL arrays, which are loaded and released
/// as they are.
#[test]
fn hotkeys_without_bindings() {
    let mut m = Model::new(2, 3);
    let item = m.add_item(2, 1, 0);
    m.calls.clear();
    move_hotkeys(&mut m, 1, item);
    let new = m.item_pair[item];
    assert_eq!(m.pairs.get(&new), Some(&(1, (None, None))));
    assert!(m.calls.contains(&Load(new, None, None)));
    assert_eq!(
        &m.calls[m.calls.len() - 2..],
        &[Release(None), Release(None)]
    );
}

/// Moving into the same scene still registers the pair again.
#[test]
fn hotkeys_move_within_the_same_scene() {
    let mut m = Model::new(2, 3);
    let item = m.add_item(2, 1, 1);
    let old = m.item_pair[item];
    m.pairs.insert(old, (1, (Some(5), None)));
    move_hotkeys(&mut m, 1, item);
    let new = m.item_pair[item];
    assert_ne!(new, old);
    assert_eq!(m.pairs.get(&new), Some(&(1, (Some(5), None))));
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 256, ..ProptestConfig::default() })]
    /// Any move between two scenes of any counts: the child ends with the
    /// counts the new scene gives in place of the old scene's, and never
    /// goes below the smaller of its start and end.
    #[test]
    fn counts_move_with_the_item(
        from in proptest::option::of(0usize..3),
        to in proptest::option::of(0usize..3),
        active in 0 as c_long..3,
        parents in proptest::collection::vec((0 as c_long..4, 0 as c_long..4), 3),
        start in (4 as c_long..8, 4 as c_long..8),
    ) {
        let mut m = Model::new(3, 4);
        for (i, &(s, a)) in parents.iter().enumerate() {
            m.counts[i] = (s, a.min(s));
        }
        m.counts[3] = start;
        m.reset_lowest();
        let item = m.add_item(3, active, 0);
        move_active_child(&mut m, from, to, item);

        let mut want = start;
        if from != to && active > 0 {
            if let Some(t) = to {
                want.0 += m.counts[t].0;
                want.1 += m.counts[t].1;
            }
            if let Some(f) = from {
                want.0 -= m.counts[f].0;
                want.1 -= m.counts[f].1;
            }
        }
        prop_assert_eq!(m.counts[3], want);
        prop_assert!(m.lowest[3].0 >= start.0.min(want.0));
        prop_assert!(m.lowest[3].1 >= start.1.min(want.1));
    }
}
