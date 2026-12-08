//! Tier 1 for `obs_scene_reorder_items()` (`scene_reorder_items`): the core
//! over a model scene whose links, lock, reference and signal behave as the
//! C-owned ones do, and whose membership step is the real order rule
//! (`item_order::match_item`). Every order of length 0 to 4 over the scene's
//! items, a foreign item and NULL, on scenes of 0 to 3 items; NULL, a size of
//! 0 and a dying scene; and the C's order of calls: the reference before the
//! lock, the walk up the links (stopping at the first item the order lacks),
//! the relink, unlock, `reorder` after the unlock, release last. The cases of
//! test_scene_reorder_items (NULL and zero, empty, single and unchanged,
//! short, long, duplicate, foreign and NULL-member arrays, all permutations)
//! are among them.
use obs_scene::item_order::match_item;
use obs_scene::scene_reorder_items::{ReorderItems, reorder_items};

const SCENE: u8 = 7;
/// An item of another scene.
const FOREIGN: usize = 50;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Item {
    prev: Option<usize>,
    next: Option<usize>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Event {
    Ref,
    Lock,
    First,
    Next(usize),
    Match(usize, usize),
    Entry(usize),
    SetFirst(Option<usize>),
    SetPrev(usize, Option<usize>),
    SetNext(usize, Option<usize>),
    Unlock,
    Signal(Option<usize>),
    Release,
}

struct Model {
    items: Vec<Item>,
    first: Option<usize>,
    order: Vec<Option<usize>>,
    dying: bool,
    refs: u32,
    locked: bool,
    trace: Vec<Event>,
}

impl Model {
    /// `count` items linked bottom to top, and the order to apply.
    fn new(count: usize, order: &[Option<usize>]) -> Self {
        let items = (0..count)
            .map(|i| Item {
                prev: i.checked_sub(1),
                next: (i + 1 < count).then_some(i + 1),
            })
            .collect();
        Self {
            items,
            first: (count > 0).then_some(0),
            order: order.to_vec(),
            dying: false,
            refs: 1,
            locked: false,
            trace: Vec::new(),
        }
    }

    /// The list from `first_item` up, checking every back link.
    fn list(&self) -> Vec<usize> {
        let mut list = Vec::new();
        let mut prev = None;
        let mut at = self.first;
        while let Some(i) = at {
            assert_eq!(self.items[i].prev, prev, "prev link of {i}");
            assert!(list.len() < self.items.len(), "cycle");
            list.push(i);
            prev = at;
            at = self.items[i].next;
        }
        list
    }

    fn sets(&self) -> usize {
        self.trace
            .iter()
            .filter(|e| {
                matches!(
                    e,
                    Event::SetFirst(_) | Event::SetPrev(..) | Event::SetNext(..)
                )
            })
            .count()
    }
}

impl ReorderItems for Model {
    type Item = usize;
    type Scene = u8;

    fn get_ref(&mut self, scene: u8) -> Option<u8> {
        assert_eq!(scene, SCENE);
        assert!(!self.locked);
        self.trace.push(Event::Ref);
        if self.dying {
            return None;
        }
        self.refs += 1;
        Some(scene)
    }
    fn lock(&mut self, scene: u8) {
        assert_eq!(scene, SCENE);
        assert!(!self.locked);
        self.locked = true;
        self.trace.push(Event::Lock);
    }
    fn first_item(&mut self, scene: u8) -> Option<usize> {
        assert_eq!(scene, SCENE);
        assert!(self.locked, "first item read outside the lock");
        self.trace.push(Event::First);
        self.first
    }
    fn next(&mut self, item: usize) -> Option<usize> {
        assert!(self.locked, "next read outside the lock");
        self.trace.push(Event::Next(item));
        self.items[item].next
    }
    fn match_item(&mut self, item: usize, index: usize, order_matches: &mut bool) -> bool {
        assert!(self.locked, "check outside the lock");
        self.trace.push(Event::Match(item, index));
        match_item(&self.order, &Some(item), index, order_matches)
    }
    fn entry(&mut self, index: usize) -> Option<usize> {
        assert!(index < self.order.len(), "entry {index} read past the size");
        self.trace.push(Event::Entry(index));
        self.order[index]
    }
    fn set_first_item(&mut self, scene: u8, item: Option<usize>) {
        assert_eq!(scene, SCENE);
        assert!(self.locked);
        self.trace.push(Event::SetFirst(item));
        self.first = item;
    }
    fn set_prev(&mut self, item: usize, prev: Option<usize>) {
        assert!(self.locked);
        assert!(item < self.items.len(), "relinked an item not in the scene");
        self.trace.push(Event::SetPrev(item, prev));
        self.items[item].prev = prev;
    }
    fn set_next(&mut self, item: usize, next: Option<usize>) {
        assert!(self.locked);
        assert!(item < self.items.len(), "relinked an item not in the scene");
        self.trace.push(Event::SetNext(item, next));
        self.items[item].next = next;
    }
    fn unlock(&mut self, scene: u8) {
        assert_eq!(scene, SCENE);
        assert!(self.locked);
        self.locked = false;
        self.trace.push(Event::Unlock);
    }
    fn signal_reorder(&mut self, scene: u8) {
        assert_eq!(scene, SCENE);
        assert!(!self.locked, "reorder signalled under the lock");
        self.trace.push(Event::Signal(self.first));
    }
    fn release(&mut self, scene: u8) {
        assert_eq!(scene, SCENE);
        assert!(!self.locked);
        assert!(self.refs > 1, "released a reference not taken");
        self.refs -= 1;
        self.trace.push(Event::Release);
    }
}

/// What the C does with `order` on a scene of `count` items: the new list,
/// or `None` for a refusal.
fn expected(count: usize, order: &[Option<usize>]) -> Option<Vec<usize>> {
    if order.len() != count || count == 0 {
        return None;
    }
    let mut seen = vec![false; count];
    for entry in order {
        let i = (*entry)?;
        if i >= count || seen[i] {
            return None;
        }
        seen[i] = true;
    }
    let list: Vec<usize> = order.iter().map(|e| e.unwrap()).collect();
    (list != (0..count).collect::<Vec<_>>()).then_some(list)
}

fn run(count: usize, order: &[Option<usize>]) -> Model {
    let mut m = Model::new(count, order);
    let result = reorder_items(&mut m, Some(SCENE), order.len());
    let want = expected(count, order);
    assert_eq!(result, want.is_some(), "{count} items, order {order:?}");
    assert!(!m.locked);
    assert_eq!(m.refs, 1, "reference leaked");
    match want {
        Some(list) => {
            assert_eq!(m.list(), list);
            assert_eq!(m.trace.last(), Some(&Event::Release));
            assert_eq!(m.trace[m.trace.len() - 2], Event::Signal(Some(list[0])));
        }
        None => {
            assert_eq!(m.list(), (0..count).collect::<Vec<_>>());
            assert_eq!(m.sets(), 0, "a refused order wrote a link");
            assert!(!m.trace.iter().any(|e| matches!(e, Event::Signal(_))));
            assert_eq!(
                &m.trace[m.trace.len() - 2..],
                [Event::Unlock, Event::Release]
            );
        }
    }
    m
}

fn orders(len: usize, alphabet: &[Option<usize>]) -> Vec<Vec<Option<usize>>> {
    let mut all = vec![Vec::new()];
    for _ in 0..len {
        all = all
            .into_iter()
            .flat_map(|o| {
                alphabet.iter().map(move |a| {
                    let mut o = o.clone();
                    o.push(*a);
                    o
                })
            })
            .collect();
    }
    all
}

#[test]
fn every_order_on_small_scenes() {
    for count in 0..=3 {
        let mut alphabet: Vec<Option<usize>> = (0..count).map(Some).collect();
        alphabet.push(Some(FOREIGN));
        alphabet.push(None);
        for len in 1..=4 {
            for order in orders(len, &alphabet) {
                run(count, &order);
            }
        }
    }
}

#[test]
fn null_scene_and_zero_size_touch_nothing() {
    let mut m = Model::new(3, &[Some(2), Some(1), Some(0)]);
    assert!(!reorder_items(&mut m, None, 3));
    assert!(!reorder_items(&mut m, None, 0));
    assert!(!reorder_items(&mut m, Some(SCENE), 0));
    assert!(m.trace.is_empty());
    assert_eq!(m.list(), [0, 1, 2]);
}

#[test]
fn dying_scene_is_refused_before_the_lock() {
    let mut m = Model::new(3, &[Some(2), Some(1), Some(0)]);
    m.dying = true;
    assert!(!reorder_items(&mut m, Some(SCENE), 3));
    assert_eq!(m.trace, [Event::Ref]);
    assert_eq!(m.list(), [0, 1, 2]);
}

#[test]
fn the_characterized_cases() {
    // test_scene_reorder_items: three items A, B, C.
    let items = [Some(0), Some(1), Some(2)];
    run(3, &items[..2]);
    run(3, &[Some(0), Some(1), Some(2), Some(0)]);
    run(3, &[Some(0), Some(0), Some(1)]);
    run(3, &[Some(0), Some(FOREIGN), Some(2)]);
    run(3, &[Some(0), None, Some(2)]);
    run(3, &items);
    run(0, &[Some(0)]);
    run(1, &[Some(0)]);
    for order in [[0, 2, 1], [1, 0, 2], [1, 2, 0], [2, 0, 1], [2, 1, 0]] {
        run(3, &order.map(Some));
    }
}

#[test]
fn the_calls_come_in_the_c_order() {
    let m = run(3, &[Some(2), Some(0), Some(1)]);
    use Event::*;
    assert_eq!(
        m.trace,
        [
            Ref,
            Lock,
            First,
            Match(0, 0),
            Next(0),
            Match(1, 1),
            Next(1),
            Match(2, 2),
            Next(2),
            Entry(0),
            SetFirst(Some(2)),
            Entry(0),
            SetPrev(2, None),
            SetNext(2, None),
            Entry(1),
            SetPrev(0, Some(2)),
            SetNext(0, None),
            SetNext(2, Some(0)),
            Entry(2),
            SetPrev(1, Some(0)),
            SetNext(1, None),
            SetNext(0, Some(1)),
            Unlock,
            Signal(Some(2)),
            Release,
        ]
    );
}

#[test]
fn the_walk_stops_at_the_first_item_the_order_lacks() {
    let m = run(3, &[Some(0), Some(2), Some(FOREIGN)]);
    use Event::*;
    assert_eq!(
        m.trace,
        [
            Ref,
            Lock,
            First,
            Match(0, 0),
            Next(0),
            Match(1, 1),
            Unlock,
            Release
        ]
    );
}

#[test]
fn a_longer_order_is_refused_after_the_whole_walk() {
    let m = run(2, &[Some(1), Some(0), Some(1)]);
    use Event::*;
    assert_eq!(
        m.trace,
        [
            Ref,
            Lock,
            First,
            Match(0, 0),
            Next(0),
            Match(1, 1),
            Next(1),
            Unlock,
            Release
        ]
    );
}
