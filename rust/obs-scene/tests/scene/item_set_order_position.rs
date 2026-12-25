//! Tier 1 for `obs_sceneitem_set_order_position()`
//! (`item_set_order_position`): the core over a model scene whose links,
//! lock, reference and signal behave as the C-owned ones do
//! (`detach_sceneitem()` and `attach_sceneitem()` copied onto indexes).
//! Every position of interest on every item of lists of 1 to 6 items, the
//! NULL, detached and dying cases, and the C's order of calls: the
//! reference before the lock, detach, the head read after it, the walk up
//! the links (stopping at the last item), attach, unlock, `reorder` on the
//! parent after the unlock, release last. The cases of
//! test_scene_canvas_characterization's scene_item_set_order_position
//! (0, 1, 2, 99 and -5 on three items) are among them.
use obs_scene::item_set_order::SetOrderScene;
use obs_scene::item_set_order_position::{SetOrderPositionScene, set_order_position};

const SCENE: u8 = 7;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Item {
    prev: Option<usize>,
    next: Option<usize>,
    parent: Option<u8>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Event {
    Ref(Option<u8>),
    Lock,
    First,
    Next(usize),
    Detach(usize),
    Attach(usize, Option<usize>),
    Unlock,
    Signal(u8, bool),
    Release,
}

struct Model {
    items: Vec<Item>,
    first: Option<usize>,
    refs: u32,
    locked: bool,
    trace: Vec<Event>,
    /// The item that leaves the scene while the lock is waited for, and the
    /// scene it is in then.
    leaves: Option<(usize, Option<u8>)>,
}

impl Model {
    /// `count` items linked bottom to top, all in the scene.
    fn new(count: usize) -> Self {
        let items = (0..count)
            .map(|i| Item {
                prev: i.checked_sub(1),
                next: (i + 1 < count).then_some(i + 1),
                parent: Some(SCENE),
            })
            .collect();
        Self {
            items,
            first: (count > 0).then_some(0),
            refs: 1,
            locked: false,
            trace: Vec::new(),
            leaves: None,
        }
    }

    /// Another thread takes the item out of the scene.
    fn leave(&mut self, item: usize, parent: Option<u8>) {
        let Item { prev, next, .. } = self.items[item];
        match prev {
            Some(prev) => self.items[prev].next = next,
            None => self.first = next,
        }
        if let Some(next) = next {
            self.items[next].prev = prev;
        }
        self.items[item] = Item {
            prev: None,
            next: None,
            parent,
        };
    }

    /// The list from `first_item` up, checking every link and parent.
    fn order(&self) -> Vec<usize> {
        let mut order = Vec::new();
        let mut prev = None;
        let mut at = self.first;
        while let Some(i) = at {
            let item = self.items[i];
            assert_eq!(item.prev, prev, "prev link of {i}");
            assert_eq!(item.parent, Some(SCENE), "parent of {i}");
            assert!(order.len() < self.items.len(), "cycle");
            order.push(i);
            prev = at;
            at = item.next;
        }
        order
    }
}

impl SetOrderScene for Model {
    type Item = usize;
    type Scene = u8;
    fn parent_ref(&mut self, item: usize) -> Option<u8> {
        assert!(!self.locked);
        let parent = self.items[item].parent;
        self.trace.push(Event::Ref(parent));
        let parent = parent?;
        if self.refs == 0 {
            return None;
        }
        self.refs += 1;
        Some(parent)
    }
    fn lock(&mut self, scene: u8) {
        assert_eq!(scene, SCENE);
        assert!(!self.locked);
        self.locked = true;
        self.trace.push(Event::Lock);
        if let Some((item, parent)) = self.leaves.take() {
            self.leave(item, parent);
        }
    }
    fn in_scene(&mut self, item: usize, scene: u8) -> bool {
        assert!(self.locked, "parent read outside the lock");
        self.items[item].parent == Some(scene)
    }
    fn next(&mut self, item: usize) -> Option<usize> {
        assert!(self.locked, "next read outside the lock");
        self.trace.push(Event::Next(item));
        self.items[item].next
    }
    fn prev(&mut self, _item: usize) -> Option<usize> {
        panic!("set_order_position reads no prev link");
    }
    fn detach(&mut self, item: usize) {
        assert!(self.locked);
        self.trace.push(Event::Detach(item));
        let Item { prev, next, .. } = self.items[item];
        match prev {
            Some(prev) => self.items[prev].next = next,
            None => self.first = next,
        }
        if let Some(next) = next {
            self.items[next].prev = prev;
        }
        self.items[item].parent = None;
    }
    fn attach(&mut self, scene: u8, item: usize, after: Option<usize>) {
        assert!(self.locked);
        self.trace.push(Event::Attach(item, after));
        self.items[item].prev = after;
        self.items[item].parent = Some(scene);
        match after {
            Some(after) => {
                let next = self.items[after].next;
                self.items[item].next = next;
                if let Some(next) = next {
                    self.items[next].prev = Some(item);
                }
                self.items[after].next = Some(item);
            }
            None => {
                let first = self.first;
                self.items[item].next = first;
                if let Some(first) = first {
                    self.items[first].prev = Some(item);
                }
                self.first = Some(item);
            }
        }
    }
    fn unlock(&mut self, scene: u8) {
        assert_eq!(scene, SCENE);
        assert!(self.locked);
        self.locked = false;
        self.trace.push(Event::Unlock);
    }
    fn signal_reorder(&mut self, scene: u8) {
        self.trace.push(Event::Signal(scene, !self.locked));
    }
    fn release(&mut self, scene: u8) {
        assert_eq!(scene, SCENE);
        assert!(!self.locked);
        self.refs -= 1;
        self.trace.push(Event::Release);
    }
}

impl SetOrderPositionScene for Model {
    fn first(&mut self, scene: u8) -> Option<usize> {
        assert_eq!(scene, SCENE);
        assert!(self.locked, "head read outside the lock");
        self.trace.push(Event::First);
        self.first
    }
}

const POSITIONS: [i32; 12] = [i32::MIN, -5, -1, 0, 1, 2, 3, 4, 5, 6, 99, i32::MAX];

/// Where the item lands, as an index of the final list: the bottom for
/// position 0 or a list that was only the item, otherwise after
/// `position - 1` items above the first (stopping at the last), and right
/// after the first for 1 and every negative position (characterized, not
/// endorsed).
fn landing(rest: usize, position: i32) -> usize {
    if rest == 0 || position == 0 {
        return 0;
    }
    let steps = usize::try_from(position.saturating_sub(1)).unwrap_or(0);
    steps.min(rest - 1) + 1
}

#[test]
fn every_position_on_every_item_moves_it_and_keeps_the_c_order_of_calls() {
    for count in 1..=6 {
        for index in 0..count {
            for position in POSITIONS {
                let mut model = Model::new(count);
                set_order_position(&mut model, Some(index), position);

                let mut list: Vec<usize> = (0..count).filter(|&i| i != index).collect();
                let at = landing(list.len(), position);
                list.insert(at, index);
                assert_eq!(model.order(), list, "{count} items, {index} to {position}");

                let mut trace = vec![
                    Event::Ref(Some(SCENE)),
                    Event::Lock,
                    Event::Detach(index),
                    Event::First,
                ];
                let after = (at > 0).then(|| list[at - 1]);
                if let Some(after) = after {
                    // The walk reads the next link of every item it passes
                    // and of the last one when it stops there.
                    let steps = usize::try_from(position.saturating_sub(1)).unwrap_or(0);
                    let rest: Vec<usize> = list.iter().copied().filter(|&i| i != index).collect();
                    for &passed in rest.iter().take(steps.min(rest.len())) {
                        trace.push(Event::Next(passed));
                    }
                    assert_eq!(rest[steps.min(rest.len() - 1)], after);
                }
                trace.extend([
                    Event::Attach(index, after),
                    Event::Unlock,
                    Event::Signal(SCENE, true),
                    Event::Release,
                ]);
                assert_eq!(model.trace, trace, "{count} items, {index} to {position}");
                assert_eq!(model.refs, 1);
                assert!(!model.locked);
            }
        }
    }
}

#[test]
fn characterized_three_item_cases() {
    // test_scene_canvas_characterization's scene_item_set_order_position:
    // the top item of [a, b, c] (index 2) to each position.
    for (position, order) in [
        (0, [2, 0, 1]),
        (1, [0, 2, 1]),
        (2, [0, 1, 2]),
        (99, [0, 1, 2]),
        (-5, [0, 2, 1]),
    ] {
        let mut model = Model::new(3);
        set_order_position(&mut model, Some(2), position);
        assert_eq!(model.order(), order, "position {position}");
    }
}

#[test]
fn null_item_does_nothing() {
    let mut model = Model::new(3);
    set_order_position(&mut model, None, 1);
    assert!(model.trace.is_empty());
    assert_eq!(model.order(), [0, 1, 2]);
}

#[test]
fn detached_item_stops_at_its_null_reference() {
    let mut model = Model::new(3);
    model.items[2] = Item::default();
    model.items[1].next = None;
    set_order_position(&mut model, Some(2), 0);
    assert_eq!(model.trace, [Event::Ref(None)]);
    assert_eq!(model.order(), [0, 1]);
    assert_eq!(model.refs, 1);
}

#[test]
fn dying_scene_stops_before_the_lock() {
    let mut model = Model::new(3);
    model.refs = 0;
    set_order_position(&mut model, Some(1), 0);
    assert_eq!(model.trace, [Event::Ref(Some(SCENE))]);
    assert_eq!(model.order(), [0, 1, 2]);
    assert_eq!(model.refs, 0);
}

/// #7738: the item left the scene, for none or for another one, before the
/// lock was free. It is not put back, and nothing is signalled.
#[test]
fn an_item_that_left_while_waiting_is_left_alone() {
    for parent in [None, Some(SCENE + 1)] {
        let mut model = Model::new(3);
        model.leaves = Some((1, parent));
        set_order_position(&mut model, Some(1), 0);
        assert_eq!(model.order(), [0, 2]);
        assert_eq!(model.items[1].parent, parent);
        assert_eq!(
            model.trace,
            [
                Event::Ref(Some(SCENE)),
                Event::Lock,
                Event::Unlock,
                Event::Release,
            ]
        );
        assert_eq!(model.refs, 1);
    }
}
