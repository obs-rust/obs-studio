//! Tier 1 mirrors test_scene_enum_items.c and the removal cases of
//! test_scene_enum_items_removal.c through the safe core. The model is a set
//! of scenes (each an item list), the items' references and `removed` flags,
//! the walked scene's lock depth and a callback script that can stop the
//! walk or change the scenes. The real scenes, mutexes and references stay
//! Tier 2 and Tier 3.
use crate::obs_core::alloc_count::allocs_during;
use obs_scene::scene_enum_items::{Walk, enum_items, scene_has_item};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Call {
    Lock,
    Unlock,
    First,
    Next(u32),
    Addref(u32),
    Release(u32),
    Removed(u32),
    Generation,
    Visit(u32),
}

/// What the callback saw on one visit: the item, every item's references
/// and the lock depth.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Seen {
    item: u32,
    refs: BTreeMap<u32, i32>,
    depth: i32,
}

#[derive(Default)]
struct State {
    /// The walked scene's items, first to last.
    list: Vec<u32>,
    /// Another scene's items (a group's scene items move into).
    other: Vec<u32>,
    refs: BTreeMap<u32, i32>,
    removed: Vec<u32>,
    generation: i64,
    depth: i32,
    calls: Vec<Call>,
    seen: Vec<Seen>,
}

impl State {
    fn with(items: &[u32]) -> Self {
        Self {
            list: items.to_vec(),
            refs: items.iter().map(|&item| (item, 1)).collect(),
            ..Self::default()
        }
    }

    /// obs_sceneitem_remove(): marked removed, unlinked, the scene's
    /// reference dropped.
    fn remove(&mut self, item: u32) {
        self.removed.push(item);
        self.list.retain(|&i| i != item);
        self.generation += 1;
        *self.refs.entry(item).or_default() -= 1;
    }

    /// Into another scene (a group), keeping its reference.
    fn reparent(&mut self, item: u32) {
        self.list.retain(|&i| i != item);
        self.generation += 1;
        self.other.push(item);
    }

    fn visits(&self) -> Vec<u32> {
        self.seen.iter().map(|s| s.item).collect()
    }
}

type Script = Box<dyn FnMut(&mut State, usize, u32) -> bool>;

struct Model {
    state: State,
    script: Script,
}

impl Model {
    fn new(items: &[u32], script: impl FnMut(&mut State, usize, u32) -> bool + 'static) -> Self {
        Self {
            state: State::with(items),
            script: Box::new(script),
        }
    }

    fn run(mut self) -> State {
        enum_items(Some(&mut self));
        self.state
    }
}

impl Walk for Model {
    type Item = u32;

    fn lock(&mut self) {
        self.state.calls.push(Call::Lock);
        self.state.depth += 1;
    }

    fn unlock(&mut self) {
        self.state.calls.push(Call::Unlock);
        self.state.depth -= 1;
    }

    fn first(&mut self) -> Option<u32> {
        self.state.calls.push(Call::First);
        self.state.list.first().copied()
    }

    fn next(&mut self, item: u32) -> Option<u32> {
        self.state.calls.push(Call::Next(item));
        let list = &self.state.list;
        let at = list
            .iter()
            .position(|&i| i == item)
            .expect("next of an item outside the scene's list");
        list.get(at + 1).copied()
    }

    fn addref(&mut self, item: u32) {
        self.state.calls.push(Call::Addref(item));
        *self.state.refs.entry(item).or_default() += 1;
    }

    fn release(&mut self, item: u32) {
        self.state.calls.push(Call::Release(item));
        *self.state.refs.entry(item).or_default() -= 1;
    }

    fn removed(&mut self, item: u32) -> bool {
        self.state.calls.push(Call::Removed(item));
        assert!(
            self.state.list.contains(&item),
            "read the removed flag of an item outside the scene"
        );
        self.state.removed.contains(&item)
    }

    fn generation(&mut self) -> i64 {
        self.state.calls.push(Call::Generation);
        self.state.generation
    }

    fn visit(&mut self, item: u32) -> bool {
        self.state.calls.push(Call::Visit(item));
        let index = self.state.seen.len();
        self.state.seen.push(Seen {
            item,
            refs: self.state.refs.clone(),
            depth: self.state.depth,
        });
        (self.script)(&mut self.state, index, item)
    }
}

fn walk(items: &[u32]) -> State {
    Model::new(items, |_, _, _| true).run()
}

#[test]
fn null_scene_or_callback_calls_nothing() {
    enum_items::<Model>(None);
}

#[test]
fn empty_scene_calls_nothing() {
    let state = walk(&[]);
    assert!(state.seen.is_empty());
    assert_eq!(
        state.calls,
        [Call::Lock, Call::First, Call::Generation, Call::Unlock]
    );
    assert_eq!(state.depth, 0);
}

/// Every item once, in order, locked and with the snapshot's reference on
/// every item; all released after.
#[test]
fn visits_every_item_in_order() {
    let state = walk(&[1, 2, 3]);
    assert_eq!(state.visits(), [1, 2, 3]);
    for seen in &state.seen {
        assert_eq!(seen.depth, 1);
        assert_eq!(seen.refs, BTreeMap::from([(1, 2), (2, 2), (3, 2)]));
    }
    assert_eq!(state.refs, BTreeMap::from([(1, 1), (2, 1), (3, 1)]));
    assert_eq!(state.depth, 0);
}

#[test]
fn false_stops_the_walk() {
    for stop in 0..4 {
        let state = Model::new(&[1, 2, 3, 4], move |_, index, _| index != stop).run();
        assert_eq!(state.visits(), [1, 2, 3, 4][..=stop], "stop at {stop}");
        assert_eq!(state.refs, BTreeMap::from([(1, 1), (2, 1), (3, 1), (4, 1)]));
        assert_eq!(state.depth, 0);
    }
}

/// Removing later items: neither is passed, and their removed flag is never
/// read (they are no longer in the list); the snapshot's references keep
/// them until the end, then release them.
#[test]
fn removed_items_are_skipped() {
    let state = Model::new(&[1, 2, 3, 4], |state, index, _| {
        if index == 0 {
            state.remove(2);
            state.remove(3);
        }
        true
    })
    .run();
    assert_eq!(state.visits(), [1, 4]);
    assert!(!state.calls.contains(&Call::Removed(2)));
    assert!(!state.calls.contains(&Call::Removed(3)));
    assert_eq!(state.refs, BTreeMap::from([(1, 1), (2, 0), (3, 0), (4, 1)]));
}

/// Removing the current item, and an item still listed but marked removed
/// (its removal signals run before it is unlinked).
#[test]
fn marked_removed_items_are_skipped() {
    let state = Model::new(&[1, 2, 3], |state, index, item| {
        if index == 0 {
            state.remove(item);
            state.removed.push(3);
        }
        true
    })
    .run();
    assert_eq!(state.visits(), [1, 2]);
    assert!(state.calls.contains(&Call::Removed(3)));
    assert_eq!(state.refs, BTreeMap::from([(1, 0), (2, 1), (3, 1)]));
}

/// An item moved into a group's scene is not passed, nor read.
#[test]
fn reparented_items_are_skipped() {
    let state = Model::new(&[1, 2, 3], |state, index, _| {
        if index == 0 {
            state.reparent(3);
        }
        true
    })
    .run();
    assert_eq!(state.visits(), [1, 2]);
    assert!(!state.calls.contains(&Call::Removed(3)));
    assert_eq!(state.other, [3]);
    assert_eq!(state.refs, BTreeMap::from([(1, 1), (2, 1), (3, 1)]));
}

/// An item added during the walk is not in the snapshot.
#[test]
fn added_items_are_not_visited() {
    let state = Model::new(&[1, 2], |state, index, _| {
        if index == 0 {
            state.list.push(9);
            state.refs.insert(9, 1);
        }
        true
    })
    .run();
    assert_eq!(state.visits(), [1, 2]);
    assert_eq!(state.refs[&9], 1);
}

/// scene_has_item() follows the scene's own links from its first item.
#[test]
fn has_item_walks_the_list() {
    let mut model = Model::new(&[4, 5, 6], |_, _, _| true);
    assert!(scene_has_item(&mut model, 6));
    assert_eq!(
        model.state.calls,
        [Call::First, Call::Next(4), Call::Next(5)]
    );
    model.state.calls.clear();
    assert!(scene_has_item(&mut model, 4));
    assert_eq!(model.state.calls, [Call::First]);
    model.state.calls.clear();
    assert!(!scene_has_item(&mut model, 7));
    assert_eq!(
        model.state.calls,
        [Call::First, Call::Next(4), Call::Next(5), Call::Next(6)]
    );
}

/// The original's steps in order: lock; the snapshot (first item, then each
/// item's reference before its link is read); per item the removed flag, the
/// visit and the generation after it; every release in snapshot order; unlock.
#[test]
fn call_order() {
    let state = Model::new(&[1, 2], |state, index, _| {
        if index == 0 {
            state.removed.push(2);
        }
        true
    })
    .run();
    assert_eq!(
        state.calls,
        [
            Call::Lock,
            Call::First,
            Call::Addref(1),
            Call::Next(1),
            Call::Addref(2),
            Call::Next(2),
            Call::Generation,
            Call::Removed(1),
            Call::Visit(1),
            Call::Generation,
            Call::Removed(2),
            Call::Release(1),
            Call::Release(2),
            Call::Unlock,
        ]
    );
}

/// Once an item left the scene, the list decides again for every later item,
/// also after a callback that changes nothing, and an item that left and came
/// back is visited.
#[test]
fn a_changed_scene_is_walked_again() {
    let state = Model::new(&[1, 2, 3, 4], |state, index, _| {
        if index == 0 {
            state.reparent(2);
            state.reparent(4);
            state.other.retain(|&i| i != 4);
            state.list.push(4);
        }
        true
    })
    .run();
    assert_eq!(state.visits(), [1, 3, 4]);
    let firsts = state.calls.iter().filter(|&&c| c == Call::First).count();
    assert_eq!(firsts, 4, "the snapshot, then items 2, 3 and 4");
}

/// A scene of `len` items that only counts link reads, so that neither the
/// model nor its script allocates while [`enum_items`] runs.
struct Counting {
    len: usize,
    nexts: usize,
    visits: usize,
}

impl Walk for Counting {
    type Item = usize;

    fn lock(&mut self) {}
    fn unlock(&mut self) {}

    fn first(&mut self) -> Option<usize> {
        (self.len > 0).then_some(0)
    }

    fn next(&mut self, item: usize) -> Option<usize> {
        self.nexts += 1;
        let next = item + 1;
        (next < self.len).then_some(next)
    }

    fn addref(&mut self, _: usize) {}
    fn release(&mut self, _: usize) {}

    fn removed(&mut self, _: usize) -> bool {
        false
    }

    fn generation(&mut self) -> i64 {
        0
    }

    fn visit(&mut self, item: usize) -> bool {
        assert_eq!(item, self.visits);
        self.visits += 1;
        true
    }
}

fn count(len: usize) -> Counting {
    let mut walk = Counting {
        len,
        nexts: 0,
        visits: 0,
    };
    enum_items(Some(&mut walk));
    walk
}

/// A walk whose callback leaves the scene alone reads each link once (#7448).
#[test]
fn an_unchanged_scene_is_walked_once() {
    for len in [0, 1, 16, 64, 65, 200] {
        let walk = count(len);
        assert_eq!(walk.visits, len, "{len} items");
        assert_eq!(walk.nexts, len, "{len} items");
    }
}

/// Up to 64 items need no heap allocation (#7448).
#[test]
fn a_small_scene_allocates_nothing() {
    for len in [0, 1, 16, 64] {
        let allocs = allocs_during(|| assert_eq!(count(len).visits, len));
        assert_eq!(allocs, 0, "{len} items");
    }
    assert!(allocs_during(|| assert_eq!(count(65).visits, 65)) > 0);
}
