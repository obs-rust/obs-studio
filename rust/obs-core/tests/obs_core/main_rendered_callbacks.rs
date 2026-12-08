//! Safe main-rendered registration policy, mirroring the cases of the
//! unchanged `test_main_rendered_callbacks_api.c` (and its extracted-body
//! twin `test_main_rendered_callbacks.c`) over a model array. Every case runs
//! on an empty array and, where the C does, on one seeded with a tail row.
//! Entries are (function, parameter) tokens: function 0 and parameter 0 stand
//! for NULL, which the C stores as data and never calls during registration.
use obs_core::main_rendered_callbacks::{self, Registry};

type Row = (u8, u8);
const ONE: u8 = 1;
const TWO: u8 = 2;
const A: u8 = 1;
const B: u8 = 2;
const TAIL: Row = (ONE, 9);

#[derive(Default)]
struct List {
    rows: Vec<Row>,
    locked: bool,
    locks: usize,
}
impl Registry for List {
    type Entry = Row;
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
    fn get(&self, index: usize) -> Row {
        assert!(self.locked);
        self.rows[index]
    }
    fn insert(&mut self, index: usize, entry: Row) {
        assert!(self.locked);
        self.rows.insert(index, entry);
    }
    fn erase(&mut self, index: usize) {
        assert!(self.locked);
        self.rows.remove(index);
    }
}

fn setup(seeded: bool) -> List {
    let mut list = List::default();
    if seeded {
        main_rendered_callbacks::add(&mut list, TAIL);
    }
    list
}

/// `expect_list`: the expected head, then the seeded tail when present, with
/// the lock released after every operation.
fn expect(list: &List, head: &[Row], seeded: bool) {
    let mut expected = head.to_vec();
    if seeded {
        expected.push(TAIL);
    }
    assert_eq!(list.rows, expected);
    assert!(!list.locked);
}

fn add(list: &mut List, row: Row) {
    let before = list.locks;
    main_rendered_callbacks::add(list, row);
    assert_eq!(list.locks, before + 1, "one lock per registration");
}

fn remove(list: &mut List, row: Row) {
    let before = list.locks;
    main_rendered_callbacks::remove(list, row);
    assert_eq!(list.locks, before + 1, "one lock per removal");
}

fn prepends_without_calling(seeded: bool) {
    let mut list = setup(seeded);
    add(&mut list, (ONE, A));
    expect(&list, &[(ONE, A)], seeded);
    add(&mut list, (TWO, A));
    add(&mut list, (ONE, B));
    expect(&list, &[(ONE, B), (TWO, A), (ONE, A)], seeded);
}

#[test]
fn prepends_without_calling_empty_and_seeded() {
    prepends_without_calling(false);
    prepends_without_calling(true);
}

fn duplicates_and_first_match_removal(seeded: bool) {
    let mut list = setup(seeded);
    // Stored order C, A, B, A distinguishes first from last/all removal.
    add(&mut list, (ONE, A));
    add(&mut list, (TWO, A));
    add(&mut list, (ONE, A));
    add(&mut list, (TWO, B));
    expect(&list, &[(TWO, B), (ONE, A), (TWO, A), (ONE, A)], seeded);
    remove(&mut list, (ONE, A));
    expect(&list, &[(TWO, B), (TWO, A), (ONE, A)], seeded);
    // Each component must match; sharing just one component is insufficient.
    remove(&mut list, (ONE, B));
    remove(&mut list, (TWO, 0));
    expect(&list, &[(TWO, B), (TWO, A), (ONE, A)], seeded);
    remove(&mut list, (ONE, A));
    remove(&mut list, (ONE, A));
    expect(&list, &[(TWO, B), (TWO, A)], seeded);
}

#[test]
fn duplicates_and_first_match_removal_empty_and_seeded() {
    duplicates_and_first_match_removal(false);
    duplicates_and_first_match_removal(true);
}

fn absent_removal_is_a_noop(seeded: bool) {
    let mut list = setup(seeded);
    for _ in 0..3 {
        remove(&mut list, (ONE, A));
        remove(&mut list, (0, 0));
        expect(&list, &[], seeded);
    }
}

#[test]
fn absent_removal_is_a_noop_empty_and_seeded() {
    absent_removal_is_a_noop(false);
    absent_removal_is_a_noop(true);
}

fn null_tokens_are_data(seeded: bool) {
    let mut list = setup(seeded);
    add(&mut list, (0, 0));
    add(&mut list, (ONE, 0));
    add(&mut list, (0, A));
    expect(&list, &[(0, A), (ONE, 0), (0, 0)], seeded);
    remove(&mut list, (0, 0));
    expect(&list, &[(0, A), (ONE, 0)], seeded);
    remove(&mut list, (0, A));
    remove(&mut list, (ONE, 0));
    expect(&list, &[], seeded);
}

#[test]
fn null_tokens_are_data_empty_and_seeded() {
    null_tokens_are_data(false);
    null_tokens_are_data(true);
}

#[test]
fn removal_can_reach_the_tail() {
    let mut list = setup(true);
    add(&mut list, (TWO, A));
    remove(&mut list, TAIL);
    expect(&list, &[(TWO, A)], false);
    remove(&mut list, (TWO, A));
    expect(&list, &[], false);
}
