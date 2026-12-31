//! Tier 1: `obs_source::signal_audio_data` over a recording model of the
//! source's capture list, mirroring every `test_source_signal_audio_data`
//! case plus the order of every read and the lock's scope.
use obs_source::signal_audio_data::{Locked, Position, Source, signal};
use std::cell::RefCell;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Event {
    Lock,
    Count,
    Call { index: usize, id: u32, locked: bool },
    Unlock,
}

#[derive(Default)]
struct State {
    locked: bool,
    /// Callback ids, in registration order.
    list: Vec<u32>,
    /// Ids a call of this id appends to the list.
    grow: Option<(u32, Vec<u32>)>,
    /// A call of the first id removes the second one.
    remove: Vec<(u32, u32)>,
    events: Vec<Event>,
}

struct Model(RefCell<State>, Position);

struct Guard<'a>(&'a Model);

impl Locked for Guard<'_> {
    fn count(&self) -> usize {
        let mut state = self.0.0.borrow_mut();
        state.events.push(Event::Count);
        state.list.len()
    }
    fn call(&mut self, index: usize) {
        let mut state = self.0.0.borrow_mut();
        let id = state.list[index];
        let locked = state.locked;
        state.events.push(Event::Call { index, id, locked });
        if let Some((grower, added)) = state.grow.clone()
            && grower == id
        {
            state.list.extend(added);
        }
        for (remover, removed) in state.remove.clone() {
            if remover == id
                && let Some(index) = state.list.iter().position(|id| *id == removed)
            {
                state.list.remove(index);
                self.0.1.erased(index);
            }
        }
    }
}

impl Drop for Guard<'_> {
    fn drop(&mut self) {
        let mut state = self.0.0.borrow_mut();
        assert!(state.locked);
        state.locked = false;
        state.events.push(Event::Unlock);
    }
}

impl Source for Model {
    type Locked<'a> = Guard<'a>;
    fn lock(&self) -> Guard<'_> {
        let mut state = self.0.borrow_mut();
        assert!(!state.locked, "the walk locks once");
        state.locked = true;
        state.events.push(Event::Lock);
        Guard(self)
    }
    fn position(&self) -> &Position {
        &self.1
    }
}

fn model(list: &[u32]) -> Model {
    let state = State {
        list: list.to_vec(),
        ..State::default()
    };
    Model(RefCell::new(state), Position::new())
}

fn call(index: usize, id: u32) -> Event {
    Event::Call {
        index,
        id,
        locked: true,
    }
}

/// The ids called by one walk, in order.
fn walk(list: &[u32]) -> Vec<u32> {
    let source = model(list);
    signal(&source);
    let state = source.0.borrow();
    assert!(!state.locked);
    state
        .events
        .iter()
        .filter_map(|event| match event {
            Event::Call { id, locked, .. } => {
                assert!(locked);
                Some(*id)
            }
            _ => None,
        })
        .collect()
}

#[test]
fn no_callbacks() {
    let source = model(&[]);
    signal(&source);
    assert_eq!(
        source.0.borrow().events,
        [Event::Lock, Event::Count, Event::Unlock]
    );
}

#[test]
fn newest_first_under_mutex() {
    // {1, A}, {2, B}, {1, C} as ids 1..=3.
    let source = model(&[1, 2, 3]);
    signal(&source);
    assert_eq!(
        source.0.borrow().events,
        [
            Event::Lock,
            Event::Count,
            call(2, 3),
            call(1, 2),
            call(0, 1),
            Event::Unlock,
        ]
    );
    assert_eq!(source.0.borrow().list, [1, 2, 3]);
}

#[test]
fn duplicates_called_per_entry() {
    // {1, A}, {2, A}, {1, A}, {1, B}: the pair {1, A} is id 1 twice.
    assert_eq!(walk(&[1, 2, 1, 3]), [3, 1, 2, 1]);
    // the oldest {1, A} removed: the newer one keeps its place
    assert_eq!(walk(&[2, 1, 3]), [3, 1, 2]);
    assert_eq!(walk(&[2, 3]), [3, 2]);
}

#[test]
fn removal_mid_sequence() {
    assert_eq!(walk(&[1, 2, 3, 4]), [4, 3, 2, 1]);
    assert_eq!(walk(&[1, 3, 4]), [4, 3, 1]);
    assert_eq!(walk(&[3]), [3]);
    assert_eq!(walk(&[3, 2, 1]), [1, 2, 3]);
    assert_eq!(walk(&[]), Vec::<u32>::new());
}

#[test]
fn growth_during_walk() {
    let source = model(&[1, 2, 3]);
    source.0.borrow_mut().grow = Some((3, vec![9; 64]));
    signal(&source);
    let state = source.0.borrow();
    assert_eq!(
        state.events,
        [
            Event::Lock,
            Event::Count,
            call(2, 3),
            call(1, 2),
            call(0, 1),
            Event::Unlock,
        ]
    );
    assert_eq!(state.list.len(), 3 + 64);
}

#[test]
fn every_length() {
    for len in 0..40usize {
        let ids: Vec<u32> = (0..len).map(|i| u32::try_from(i).unwrap()).collect();
        let source = model(&ids);
        signal(&source);
        let state = source.0.borrow();
        let calls: Vec<usize> = state
            .events
            .iter()
            .filter_map(|event| match event {
                Event::Call { index, locked, .. } => {
                    assert!(locked);
                    Some(*index)
                }
                _ => None,
            })
            .collect();
        assert_eq!(calls, (0..len).rev().collect::<Vec<_>>());
        assert_eq!(state.events.first(), Some(&Event::Lock));
        assert_eq!(state.events.last(), Some(&Event::Unlock));
        assert_eq!(
            state.events.iter().filter(|e| **e == Event::Count).count(),
            1
        );
    }
}

/// The ids one walk calls when a call of the first id of a pair removes the
/// second one.
fn walk_removing(list: &[u32], remove: &[(u32, u32)]) -> Vec<u32> {
    let source = model(list);
    source.0.borrow_mut().remove = remove.to_vec();
    signal(&source);
    let state = source.0.borrow();
    assert!(!state.locked);
    let id = |event: &Event| match event {
        Event::Call { id, .. } => Some(*id),
        _ => None,
    };
    state.events.iter().filter_map(id).collect()
}

#[test]
fn a_call_removes_an_entry() {
    let list = [1, 2, 3, 4];
    // itself: the newest, one in the middle, the oldest, all of them
    assert_eq!(walk_removing(&list, &[(4, 4)]), [4, 3, 2, 1]);
    assert_eq!(walk_removing(&list, &[(2, 2)]), [4, 3, 2, 1]);
    assert_eq!(walk_removing(&list, &[(1, 1)]), [4, 3, 2, 1]);
    let all = [(4, 4), (3, 3), (2, 2), (1, 1)];
    assert_eq!(walk_removing(&list, &all), [4, 3, 2, 1]);
    // one still to come
    assert_eq!(walk_removing(&list, &[(3, 2)]), [4, 3, 1]);
    assert_eq!(walk_removing(&list, &[(4, 1), (4, 3), (4, 2)]), [4]);
    // one called already
    assert_eq!(walk_removing(&list, &[(2, 4)]), [4, 3, 2, 1]);
    assert_eq!(walk_removing(&list, &[(1, 4), (1, 2)]), [4, 3, 2, 1]);
}

#[test]
fn an_entry_erased_without_a_walk_moves_nothing() {
    let position = Position::new();
    position.erased(0);
    position.erased(usize::MAX);
    assert_eq!(format!("{position:?}"), format!("{:?}", Position::new()));
}
