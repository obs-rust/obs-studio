//! Tier 1: the context list trio (#6387) over an arena host that checks every
//! slot write happens under the list mutex.

use obs_core::context_list::{ListHost, insert, remove, wait};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Slot {
    Head(usize),
    Next(usize),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Node {
    mutex: Option<usize>,
    prev_next: Option<Slot>,
    next: Option<usize>,
}

#[derive(Default)]
struct Arena {
    heads: Vec<Option<usize>>,
    nodes: Vec<Node>,
    held: Vec<usize>,
    locks: Vec<usize>,
}

impl Arena {
    fn new(lists: usize, nodes: usize) -> Self {
        Self {
            heads: vec![None; lists],
            nodes: vec![Node::default(); nodes],
            ..Self::default()
        }
    }

    fn assert_held(&self) {
        assert!(!self.held.is_empty(), "list touched without its mutex");
    }

    /// The list from head `list`, checking every back link.
    fn walk(&self, list: usize) -> Vec<usize> {
        let mut out = Vec::new();
        let mut slot = Slot::Head(list);
        let mut at = self.heads[list];
        while let Some(node) = at {
            assert_eq!(
                self.nodes[node].prev_next,
                Some(slot),
                "back link of {node}"
            );
            out.push(node);
            slot = Slot::Next(node);
            at = self.nodes[node].next;
        }
        out
    }
}

impl ListHost for Arena {
    type Context = usize;
    type Mutex = usize;
    type Slot = Slot;

    fn mutex(&mut self, context: usize) -> Option<usize> {
        self.nodes[context].mutex
    }
    fn set_mutex(&mut self, context: usize, mutex: usize) {
        self.nodes[context].mutex = Some(mutex);
    }
    fn lock(&mut self, mutex: usize) {
        self.held.push(mutex);
        self.locks.push(mutex);
    }
    fn unlock(&mut self, mutex: usize) {
        assert_eq!(self.held.pop(), Some(mutex), "unlocked a mutex not held");
    }
    fn prev_next(&mut self, context: usize) -> Option<Slot> {
        self.nodes[context].prev_next
    }
    fn set_prev_next(&mut self, context: usize, slot: Option<Slot>) {
        self.assert_held();
        self.nodes[context].prev_next = slot;
    }
    fn set_next(&mut self, context: usize, next: Option<usize>) {
        self.assert_held();
        self.nodes[context].next = next;
    }
    fn next_slot(&mut self, context: usize) -> Slot {
        Slot::Next(context)
    }
    fn read(&mut self, slot: Slot) -> Option<usize> {
        match slot {
            Slot::Head(list) => self.heads[list],
            Slot::Next(node) => self.nodes[node].next,
        }
    }
    fn write(&mut self, slot: Slot, context: Option<usize>) {
        self.assert_held();
        match slot {
            Slot::Head(list) => self.heads[list] = context,
            Slot::Next(node) => self.nodes[node].next = context,
        }
    }
}

#[test]
fn insert_into_empty_list_links_the_head() {
    let mut a = Arena::new(1, 1);
    insert(&mut a, 0, 7, Slot::Head(0));
    assert_eq!(a.walk(0), [0]);
    assert_eq!(a.nodes[0].mutex, Some(7));
    assert_eq!(a.nodes[0].next, None);
    assert_eq!(a.locks, [7]);
    assert!(a.held.is_empty());
}

#[test]
fn insert_puts_the_newest_first() {
    let mut a = Arena::new(1, 3);
    for node in 0..3 {
        insert(&mut a, node, 7, Slot::Head(0));
    }
    assert_eq!(a.walk(0), [2, 1, 0]);
    assert_eq!(a.nodes[1].prev_next, Some(Slot::Next(2)));
    assert_eq!(a.locks, [7, 7, 7]);
}

#[test]
fn remove_head_middle_and_tail() {
    for (gone, left) in [(3, [2, 1, 0]), (1, [3, 2, 0]), (0, [3, 2, 1])] {
        let mut a = Arena::new(1, 4);
        for node in 0..4 {
            insert(&mut a, node, 7, Slot::Head(0));
        }
        remove(&mut a, gone);
        assert_eq!(a.walk(0), left, "removing {gone}");
        assert_eq!(a.nodes[gone].prev_next, None);
        assert_eq!(a.nodes[gone].mutex, Some(7), "mutex kept");
        assert!(a.held.is_empty());
    }
}

#[test]
fn removed_entry_keeps_its_next() {
    let mut a = Arena::new(1, 2);
    insert(&mut a, 0, 7, Slot::Head(0));
    insert(&mut a, 1, 7, Slot::Head(0));
    remove(&mut a, 1);
    assert_eq!(a.nodes[1].next, Some(0));
    assert_eq!(a.walk(0), [0]);
}

#[test]
fn remove_twice_and_remove_unlinked_do_nothing() {
    let mut a = Arena::new(1, 2);
    insert(&mut a, 0, 7, Slot::Head(0));
    remove(&mut a, 0);
    let locks = a.locks.len();
    remove(&mut a, 0);
    remove(&mut a, 1);
    assert_eq!(a.locks.len(), locks, "no lock for an unlinked context");
    assert_eq!(a.walk(0), [] as [usize; 0]);
}

#[test]
fn remove_only_entry_empties_the_list() {
    let mut a = Arena::new(1, 1);
    insert(&mut a, 0, 7, Slot::Head(0));
    remove(&mut a, 0);
    assert_eq!(a.heads[0], None);
}

#[test]
fn reinsert_after_remove() {
    let mut a = Arena::new(2, 2);
    insert(&mut a, 0, 7, Slot::Head(0));
    insert(&mut a, 1, 7, Slot::Head(0));
    remove(&mut a, 0);
    insert(&mut a, 0, 8, Slot::Head(1));
    assert_eq!(a.walk(0), [1]);
    assert_eq!(a.walk(1), [0]);
    assert_eq!(a.nodes[0].mutex, Some(8));
}

#[test]
fn wait_without_a_list_takes_no_lock() {
    let mut a = Arena::new(1, 1);
    wait(&mut a, 0);
    assert!(a.locks.is_empty());
}

#[test]
fn wait_takes_and_drops_the_list_mutex() {
    let mut a = Arena::new(1, 1);
    insert(&mut a, 0, 7, Slot::Head(0));
    a.locks.clear();
    wait(&mut a, 0);
    assert_eq!(a.locks, [7]);
    assert!(a.held.is_empty());
    remove(&mut a, 0);
    a.locks.clear();
    wait(&mut a, 0);
    assert_eq!(a.locks, [7], "a removed context still waits on its list");
}
