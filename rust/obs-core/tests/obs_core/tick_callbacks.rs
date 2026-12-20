//! Safe registration behavior and lock discipline (no independent threads).
use obs_core::tick_callbacks::{self, Registry};
use std::cell::{Cell, RefCell};

#[derive(Default)]
struct List {
    rows: Vec<(u8, u8)>,
    locked: bool,
    locks: usize,
}
impl Registry for List {
    type Entry = (u8, u8);
    fn lock(&mut self) {
        assert!(!self.locked);
        self.locked = true;
        self.locks += 1;
    }
    fn unlock(&mut self) {
        assert!(self.locked);
        self.locked = false;
    }
    fn len(&self) -> usize {
        assert!(self.locked);
        self.rows.len()
    }
    fn get(&self, index: usize) -> Self::Entry {
        assert!(self.locked);
        self.rows[index]
    }
    fn insert(&mut self, index: usize, entry: Self::Entry) {
        assert!(self.locked);
        self.rows.insert(index, entry);
    }
    fn erase(&mut self, index: usize) {
        assert!(self.locked);
        self.rows.remove(index);
    }
}

#[test]
fn registration_order_pairs_duplicates_and_absent_removal() {
    let mut list = List::default();
    for pair in [(1, 1), (2, 1), (1, 2), (1, 1)] {
        tick_callbacks::add(&mut list, pair);
    }
    assert_eq!(list.rows, [(1, 1), (1, 2), (2, 1), (1, 1)]);
    assert_eq!(
        list.rows.iter().rev().copied().collect::<Vec<_>>(),
        [(1, 1), (2, 1), (1, 2), (1, 1)]
    );
    tick_callbacks::remove(&mut list, (1, 1));
    assert_eq!(list.rows, [(1, 2), (2, 1), (1, 1)]);
    tick_callbacks::remove(&mut list, (2, 2));
    assert_eq!(list.rows, [(1, 2), (2, 1), (1, 1)]);
    for pair in [(1, 1), (1, 2), (2, 1), (1, 1)] {
        tick_callbacks::remove(&mut list, pair);
    }
    assert!(list.rows.is_empty());
    assert!(!list.locked);
    assert_eq!(list.locks, 10);
}

#[test]
fn test_transition_recursive_destination_timing_tick_registration_lifetime() {
    // Registration and removal around timing_tick in the unchanged C test.
    // Frame timing itself remains covered by that live Tier 2 test.
    let mut list = List::default();
    tick_callbacks::add(&mut list, (1, 0));
    assert_eq!(list.rows, [(1, 0)]);
    tick_callbacks::remove(&mut list, (1, 0));
    assert!(list.rows.is_empty());
    assert!(!list.locked);
    assert_eq!(list.locks, 2);
}
struct Pass {
    rows: RefCell<Vec<(u8, u8)>>,
    locks: Cell<u32>,
    unlocks: Cell<u32>,
}

struct Handle<'a>(&'a Pass);

impl Pass {
    fn new(rows: impl IntoIterator<Item = (u8, u8)>) -> Self {
        Self {
            rows: RefCell::new(rows.into_iter().collect()),
            locks: Cell::new(0),
            unlocks: Cell::new(0),
        }
    }
}

fn handle(pass: &Pass) -> Handle<'_> {
    Handle(pass)
}

impl Registry for Handle<'_> {
    type Entry = (u8, u8);

    fn lock(&mut self) {
        self.0.locks.set(self.0.locks.get() + 1);
    }

    fn unlock(&mut self) {
        self.0.unlocks.set(self.0.unlocks.get() + 1);
    }

    fn len(&self) -> usize {
        self.0.rows.borrow().len()
    }

    fn get(&self, index: usize) -> Self::Entry {
        self.0.rows.borrow()[index]
    }

    fn insert(&mut self, index: usize, entry: Self::Entry) {
        self.0.rows.borrow_mut().insert(index, entry);
    }

    fn erase(&mut self, index: usize) {
        self.0.rows.borrow_mut().remove(index);
    }
}

#[test]
fn dispatch_empty_takes_no_lock() {
    let pass = Pass::new([]);
    let mut calls = Vec::new();
    tick_callbacks::dispatch(&handle(&pass), |entry| calls.push(entry));
    assert!(calls.is_empty());
    assert!(pass.rows.borrow().is_empty());
    assert_eq!(pass.locks.get(), 0);
    assert_eq!(pass.unlocks.get(), 0);
}

#[test]
fn dispatch_walks_from_the_end_without_locking() {
    let pass = Pass::new([(3, 0), (2, 1), (1, 2)]);
    let mut calls = Vec::new();
    tick_callbacks::dispatch(&handle(&pass), |entry| calls.push(entry));
    assert_eq!(calls, [(1, 2), (2, 1), (3, 0)]);
    assert_eq!(*pass.rows.borrow(), [(3, 0), (2, 1), (1, 2)]);
    assert_eq!(pass.locks.get(), 0);
    assert_eq!(pass.unlocks.get(), 0);
}

#[test]
fn dispatch_callback_add_skips_nothing_and_waits_for_next_frame() {
    let pass = Pass::new([]);
    tick_callbacks::add(&mut handle(&pass), (1, 0));
    tick_callbacks::add(&mut handle(&pass), (2, 0));
    let mut frames = Vec::new();
    for frame in 1..=4 {
        let mut calls = Vec::new();
        tick_callbacks::dispatch(&handle(&pass), |entry| {
            calls.push(entry);
            if entry == (1, 0) && frame == 3 {
                tick_callbacks::add(&mut handle(&pass), (3, 0));
            }
        });
        frames.push(calls);
    }
    assert_eq!(
        frames,
        [
            vec![(1, 0), (2, 0)],
            vec![(1, 0), (2, 0)],
            vec![(1, 0), (2, 0)],
            vec![(1, 0), (2, 0), (3, 0)],
        ]
    );
    assert_eq!(*pass.rows.borrow(), [(3, 0), (2, 0), (1, 0)]);
    assert_eq!(pass.locks.get(), 3);
    assert_eq!(pass.unlocks.get(), 3);
}

#[test]
fn dispatch_callback_remove_from_callback_skips_turn_and_repeats_nothing() {
    let pass = Pass::new([]);
    tick_callbacks::add(&mut handle(&pass), (1, 0));
    tick_callbacks::add(&mut handle(&pass), (2, 0));
    tick_callbacks::add(&mut handle(&pass), (3, 0));
    let mut frames = Vec::new();
    for frame in 1..=4 {
        let mut calls = Vec::new();
        tick_callbacks::dispatch(&handle(&pass), |entry| {
            calls.push(entry);
            if entry == (1, 0) && frame == 3 {
                tick_callbacks::remove(&mut handle(&pass), (3, 0));
            }
        });
        frames.push(calls);
    }
    assert_eq!(
        frames,
        [
            vec![(1, 0), (2, 0), (3, 0)],
            vec![(1, 0), (2, 0), (3, 0)],
            vec![(1, 0), (2, 0)],
            vec![(1, 0), (2, 0)],
        ]
    );
    assert_eq!(*pass.rows.borrow(), [(2, 0), (1, 0)]);
    assert_eq!(pass.locks.get(), 4);
    assert_eq!(pass.unlocks.get(), 4);
}

#[test]
fn dispatch_self_removal_and_duplicates_use_live_pairs() {
    let pass = Pass::new([(2, 0), (1, 0), (1, 0)]);
    let mut calls = Vec::new();
    tick_callbacks::dispatch(&handle(&pass), |entry| {
        calls.push(entry);
        if entry == (1, 0) {
            tick_callbacks::remove(&mut handle(&pass), (1, 0));
        }
    });
    assert_eq!(calls, [(1, 0), (1, 0), (2, 0)]);
    assert_eq!(*pass.rows.borrow(), [(2, 0)]);
    assert_eq!(pass.locks.get(), 2);
    assert_eq!(pass.unlocks.get(), 2);
    let mut second = Vec::new();
    tick_callbacks::dispatch(&handle(&pass), |entry| second.push(entry));
    assert_eq!(second, [(2, 0)]);
    assert_eq!(pass.locks.get(), 2);
    assert_eq!(pass.unlocks.get(), 2);
}

#[test]
fn dispatch_walks_more_than_32_rows_with_live_removal() {
    let pass = Pass::new((0..40u8).rev().map(|id| (id, id)));
    let mut calls = Vec::new();
    tick_callbacks::dispatch(&handle(&pass), |entry| {
        calls.push(entry);
        if entry == (0, 0) {
            tick_callbacks::remove(&mut handle(&pass), (10, 10));
        }
    });
    assert_eq!(calls.len(), 39);
    assert_eq!(calls.first(), Some(&(0, 0)));
    assert_eq!(calls.last(), Some(&(39, 39)));
    assert!(!calls.contains(&(10, 10)));
    assert_eq!(pass.rows.borrow().len(), 39);
    assert_eq!(pass.locks.get(), 1);
    assert_eq!(pass.unlocks.get(), 1);
}
