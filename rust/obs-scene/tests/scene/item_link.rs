//! Tier 1 mirrors test_scene_item_link.c through the safe core: a model of
//! scenes (their first item) and items (prev, next, parent) where every read
//! and write is logged in order. The moves of the C test (up, down, top,
//! bottom, every position, into and out of a group, removal) are run as the
//! detach and attach calls their callers make, and the whole list is checked
//! after each one. The real scenes and their callers stay Tier 2 and Tier 3.

use obs_scene::item_link::{ItemLink, attach, detach};
use proptest::prelude::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Call {
    Prev(usize),
    Next(usize),
    Parent(usize),
    First(usize),
    SetPrev(usize, Option<usize>),
    SetNext(usize, Option<usize>),
    SetParent(usize, Option<usize>),
    SetFirst(usize, Option<usize>),
}
use Call::*;

#[derive(Clone, Debug, Default)]
struct Model {
    first: Vec<Option<usize>>,
    prev: Vec<Option<usize>>,
    next: Vec<Option<usize>>,
    parent: Vec<Option<usize>>,
    calls: Vec<Call>,
}

impl Model {
    fn new(scenes: usize, items: usize) -> Self {
        Model {
            first: vec![None; scenes],
            prev: vec![None; items],
            next: vec![None; items],
            parent: vec![None; items],
            calls: Vec::new(),
        }
    }

    /// Scene `scene` holding `order` (bottom first), well linked.
    fn with_list(mut self, scene: usize, order: &[usize]) -> Self {
        self.first[scene] = order.first().copied();
        for (idx, &item) in order.iter().enumerate() {
            self.parent[item] = Some(scene);
            self.prev[item] = idx.checked_sub(1).map(|p| order[p]);
            self.next[item] = order.get(idx + 1).copied();
        }
        self
    }

    /// The scene's list from its first item, checked to be doubly linked
    /// to the scene.
    fn list(&self, scene: usize) -> Vec<usize> {
        let mut out = Vec::new();
        let mut prev = None;
        let mut item = self.first[scene];
        while let Some(i) = item {
            assert!(out.len() <= self.prev.len(), "cycle in scene {scene}");
            assert_eq!(self.parent[i], Some(scene), "parent of {i}");
            assert_eq!(self.prev[i], prev, "prev of {i}");
            out.push(i);
            prev = Some(i);
            item = self.next[i];
        }
        out
    }
}

impl ItemLink for Model {
    type Scene = usize;
    type Item = usize;

    fn prev(&mut self, item: usize) -> Option<usize> {
        self.calls.push(Prev(item));
        self.prev[item]
    }
    fn next(&mut self, item: usize) -> Option<usize> {
        self.calls.push(Next(item));
        self.next[item]
    }
    fn parent(&mut self, item: usize) -> usize {
        self.calls.push(Parent(item));
        self.parent[item].expect("detach of an item with no parent")
    }
    fn first_item(&mut self, scene: usize) -> Option<usize> {
        self.calls.push(First(scene));
        self.first[scene]
    }
    fn set_prev(&mut self, item: usize, prev: Option<usize>) {
        self.calls.push(SetPrev(item, prev));
        self.prev[item] = prev;
    }
    fn set_next(&mut self, item: usize, next: Option<usize>) {
        self.calls.push(SetNext(item, next));
        self.next[item] = next;
    }
    fn set_parent(&mut self, item: usize, parent: Option<usize>) {
        self.calls.push(SetParent(item, parent));
        self.parent[item] = parent;
    }
    fn set_first_item(&mut self, scene: usize, item: Option<usize>) {
        self.calls.push(SetFirst(scene, item));
        self.first[scene] = item;
    }
}

/// `obs_sceneitem_set_order_position()`: detach, then attach after the item
/// at `pos - 1` of the list without it (the bottom for 0).
fn move_to(m: &mut Model, scene: usize, item: usize, pos: usize) {
    detach(m, item);
    let rest = m.list(scene);
    let prev = pos.checked_sub(1).map(|p| rest[p.min(rest.len() - 1)]);
    attach(m, scene, item, prev);
}

#[test]
fn detach_middle_relinks_neighbours_and_keeps_own_links() {
    let mut m = Model::new(1, 3).with_list(0, &[0, 1, 2]);
    detach(&mut m, 1);
    assert_eq!(m.list(0), vec![0, 2]);
    assert_eq!(m.parent[1], None);
    assert_eq!((m.prev[1], m.next[1]), (Some(0), Some(2)));
    assert_eq!(
        m.calls,
        vec![
            Prev(1),
            Prev(1),
            Next(1),
            SetNext(0, Some(2)),
            Next(1),
            Next(1),
            Prev(1),
            SetPrev(2, Some(0)),
            SetParent(1, None),
        ]
    );
}

#[test]
fn detach_bottom_moves_the_scenes_first_item() {
    let mut m = Model::new(1, 3).with_list(0, &[0, 1, 2]);
    detach(&mut m, 0);
    assert_eq!(m.list(0), vec![1, 2]);
    assert_eq!((m.parent[0], m.prev[0], m.next[0]), (None, None, Some(1)));
    assert_eq!(
        m.calls,
        vec![
            Prev(0),
            Parent(0),
            Next(0),
            SetFirst(0, Some(1)),
            Next(0),
            Next(0),
            Prev(0),
            SetPrev(1, None),
            SetParent(0, None),
        ]
    );
}

#[test]
fn detach_top_and_only_items() {
    let mut m = Model::new(1, 3).with_list(0, &[0, 1, 2]);
    detach(&mut m, 2);
    assert_eq!(m.list(0), vec![0, 1]);
    assert_eq!((m.parent[2], m.prev[2], m.next[2]), (None, Some(1), None));
    assert_eq!(
        m.calls,
        vec![
            Prev(2),
            Prev(2),
            Next(2),
            SetNext(1, None),
            Next(2),
            SetParent(2, None)
        ]
    );

    let mut m = Model::new(1, 1).with_list(0, &[0]);
    detach(&mut m, 0);
    assert_eq!(m.list(0), Vec::<usize>::new());
    assert_eq!(m.parent[0], None);
    assert_eq!(
        m.calls,
        vec![
            Prev(0),
            Parent(0),
            Next(0),
            SetFirst(0, None),
            Next(0),
            SetParent(0, None)
        ]
    );
}

#[test]
fn attach_after_an_item() {
    let mut m = Model::new(1, 3).with_list(0, &[0, 2]);
    attach(&mut m, 0, 1, Some(0));
    assert_eq!(m.list(0), vec![0, 1, 2]);
    assert_eq!(
        m.calls,
        vec![
            SetPrev(1, Some(0)),
            SetParent(1, Some(0)),
            Next(0),
            SetNext(1, Some(2)),
            Next(0),
            Next(0),
            SetPrev(2, Some(1)),
            SetNext(0, Some(1)),
        ]
    );

    let mut m = Model::new(1, 3).with_list(0, &[0, 1]);
    attach(&mut m, 0, 2, Some(1));
    assert_eq!(m.list(0), vec![0, 1, 2]);
    assert_eq!(
        m.calls,
        vec![
            SetPrev(2, Some(1)),
            SetParent(2, Some(0)),
            Next(1),
            SetNext(2, None),
            Next(1),
            SetNext(1, Some(2)),
        ]
    );
}

#[test]
fn attach_at_the_bottom() {
    let mut m = Model::new(1, 3).with_list(0, &[1, 2]);
    attach(&mut m, 0, 0, None);
    assert_eq!(m.list(0), vec![0, 1, 2]);
    assert_eq!(
        m.calls,
        vec![
            SetPrev(0, None),
            SetParent(0, Some(0)),
            First(0),
            SetNext(0, Some(1)),
            First(0),
            First(0),
            SetPrev(1, Some(0)),
            SetFirst(0, Some(0)),
        ]
    );

    let mut m = Model::new(1, 1);
    attach(&mut m, 0, 0, None);
    assert_eq!(m.list(0), vec![0]);
    assert_eq!(
        m.calls,
        vec![
            SetPrev(0, None),
            SetParent(0, Some(0)),
            First(0),
            SetNext(0, None),
            First(0),
            SetFirst(0, Some(0)),
        ]
    );
}

/// An item attached after itself: the original reads `prev->next` after
/// writing `item->prev`, so the reads see the item's own fields.
#[test]
fn attach_after_itself_reads_the_fields_again() {
    let mut m = Model::new(1, 2).with_list(0, &[0, 1]);
    attach(&mut m, 0, 0, Some(0));
    assert_eq!(
        (m.prev[0], m.next[0], m.parent[0]),
        (Some(0), Some(0), Some(0))
    );
    assert_eq!(m.prev[1], Some(0));
    assert_eq!(m.first[0], Some(0));
}

/// The set_order cases of the C test, as their detach and attach calls.
#[test]
fn set_order_cases() {
    let mut m = Model::new(1, 3).with_list(0, &[0, 1, 2]);
    // a up: after b.
    detach(&mut m, 0);
    attach(&mut m, 0, 0, Some(1));
    assert_eq!(m.list(0), vec![1, 0, 2]);
    // a up again: after c.
    detach(&mut m, 0);
    attach(&mut m, 0, 0, Some(2));
    assert_eq!(m.list(0), vec![1, 2, 0]);
    // a down: after prev->prev (b).
    detach(&mut m, 0);
    attach(&mut m, 0, 0, Some(1));
    assert_eq!(m.list(0), vec![1, 0, 2]);
    // a down again: prev->prev is NULL, the bottom.
    detach(&mut m, 0);
    attach(&mut m, 0, 0, None);
    assert_eq!(m.list(0), vec![0, 1, 2]);
    // b top: after the last.
    detach(&mut m, 1);
    attach(&mut m, 0, 1, Some(2));
    assert_eq!(m.list(0), vec![0, 2, 1]);
    // b bottom.
    detach(&mut m, 1);
    attach(&mut m, 0, 1, None);
    assert_eq!(m.list(0), vec![1, 0, 2]);
}

#[test]
fn set_order_position_cases() {
    let mut m = Model::new(1, 4).with_list(0, &[0, 1, 2, 3]);
    move_to(&mut m, 0, 0, 2);
    assert_eq!(m.list(0), vec![1, 2, 0, 3]);
    move_to(&mut m, 0, 0, 3);
    assert_eq!(m.list(0), vec![1, 2, 3, 0]);
    move_to(&mut m, 0, 0, 0);
    assert_eq!(m.list(0), vec![0, 1, 2, 3]);
    move_to(&mut m, 0, 3, 1);
    assert_eq!(m.list(0), vec![0, 3, 1, 2]);
}

/// Into a group's scene (its bottom) and back to the scene's bottom.
#[test]
fn group_add_remove_cases() {
    let mut m = Model::new(2, 4).with_list(0, &[0, 1, 3, 2]);
    detach(&mut m, 1);
    attach(&mut m, 1, 1, None);
    assert_eq!(m.list(0), vec![0, 3, 2]);
    assert_eq!(m.list(1), vec![1]);
    detach(&mut m, 2);
    attach(&mut m, 1, 2, None);
    assert_eq!(m.list(0), vec![0, 3]);
    assert_eq!(m.list(1), vec![2, 1]);
    detach(&mut m, 2);
    attach(&mut m, 0, 2, None);
    assert_eq!(m.list(0), vec![2, 0, 3]);
    assert_eq!(m.list(1), vec![1]);
    detach(&mut m, 1);
    attach(&mut m, 0, 1, None);
    assert_eq!(m.list(0), vec![1, 2, 0, 3]);
    assert_eq!(m.list(1), Vec::<usize>::new());
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 256, ..ProptestConfig::default() })]
    /// Any well-linked list: moving any item to any position keeps the list
    /// well linked and in the order a Vec move gives.
    #[test]
    fn moves_match_a_vec(len in 1usize..8, moves in proptest::collection::vec((0usize..8, 0usize..8), 0..12)) {
        let order: Vec<usize> = (0..len).collect();
        let mut m = Model::new(1, len).with_list(0, &order);
        let mut expected = order;
        for (pick, pos) in moves {
            let item = expected[pick % len];
            let pos = pos % len;
            expected.retain(|&i| i != item);
            expected.insert(pos, item);
            move_to(&mut m, 0, item, pos);
            prop_assert_eq!(m.list(0), expected.clone());
        }
    }
}
