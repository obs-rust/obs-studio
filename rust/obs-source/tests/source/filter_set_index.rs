//! Tier 1 mirrors of test_source_filter_set_index.c without FFI or unsafe
//! code.
use core::ffi::CStr;
use obs_source::filter_set_order::{
    FILTER_PARAMETER, FilterChain, SET_INDEX_FUNCTION, SOURCE_PARAMETER, set_index,
};
use std::cell::{Cell, RefCell};

/// The most filters a chain gets here.
const FILTERS: usize = 7;
/// The id of the filter that is on no list.
const OUTSIDER: usize = 99;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Event {
    Lock,
    Count,
    At(usize),
    Move(usize, usize),
    /// A filter and its new target (`None`: the source).
    Target(usize, Option<usize>),
    Unlock,
    Signal,
}

/// A model source: its list holds filter ids and every call is recorded in
/// order.
struct Model {
    list: RefCell<Vec<usize>>,
    /// Each filter's target: `None` untouched, `Some(None)` the source.
    targets: RefCell<Vec<Option<Option<usize>>>>,
    locked: Cell<bool>,
    events: RefCell<Vec<Event>>,
}

impl Model {
    fn new(count: usize) -> Self {
        Self {
            list: RefCell::new((0..count).collect()),
            targets: RefCell::new(vec![None; FILTERS]),
            locked: Cell::new(false),
            events: RefCell::new(Vec::new()),
        }
    }
    fn push(&self, event: Event) {
        self.events.borrow_mut().push(event);
    }
    fn events(&self) -> Vec<Event> {
        self.events.borrow().clone()
    }
    fn signals(&self) -> usize {
        self.events()
            .iter()
            .filter(|e| **e == Event::Signal)
            .count()
    }
    fn list(&self) -> Vec<usize> {
        self.list.borrow().clone()
    }
    /// Every listed filter targets the next one, the last one the source.
    fn assert_retargeted(&self) {
        let list = self.list();
        let targets = self.targets.borrow();
        for (i, filter) in list.iter().enumerate() {
            assert_eq!(targets[*filter], Some(list.get(i + 1).copied()));
        }
    }
    fn assert_untargeted(&self) {
        assert!(self.targets.borrow().iter().all(Option::is_none));
    }
}

impl FilterChain for Model {
    type Filter = usize;
    fn lock(&self) {
        assert!(!self.locked.replace(true), "locked twice");
        self.push(Event::Lock);
    }
    fn count(&self) -> usize {
        assert!(self.locked.get());
        self.push(Event::Count);
        self.list.borrow().len()
    }
    fn filter(&self, index: usize) -> usize {
        assert!(self.locked.get());
        self.push(Event::At(index));
        self.list.borrow()[index]
    }
    fn move_filter(&self, from: usize, to: usize) {
        assert!(self.locked.get());
        self.push(Event::Move(from, to));
        let mut list = self.list.borrow_mut();
        // The trait's contract, which `da_move_item()` relies on: both ends
        // are entries of the list (#6511).
        assert!(from < list.len() && to < list.len(), "moved past the list");
        let filter = list.remove(from);
        list.insert(to, filter);
    }
    fn set_target(&self, filter: usize, target: Option<usize>) {
        assert!(self.locked.get());
        self.push(Event::Target(filter, target));
        self.targets.borrow_mut()[filter] = Some(target);
    }
    fn unlock(&self) {
        assert!(self.locked.replace(false), "unlocked while not locked");
        self.push(Event::Unlock);
    }
    fn signal(&self) {
        assert!(!self.locked.get(), "signalled under the lock");
        self.push(Event::Signal);
    }
}

fn no_log(function: &'static CStr, parameter: &'static CStr) {
    panic!("logged {function:?}: {parameter:?}");
}

/// The list after `filter` moves from `idx` to `index`, as `da_move_item()`
/// leaves it.
fn moved(count: usize, idx: usize, index: usize) -> Vec<usize> {
    let mut list: Vec<usize> = (0..count).collect();
    let filter = list.remove(idx);
    list.insert(index, filter);
    list
}

/// The events of the retarget: each step reads the count twice, the next
/// filter before the one it writes, which targets the filter after it — the
/// last one the source — and a final read ends the loop.
fn retarget_events(list: &[usize]) -> Vec<Event> {
    let mut events = Vec::new();
    for (i, filter) in list.iter().enumerate() {
        events.extend([Event::Count, Event::Count]);
        let next = match list.get(i + 1) {
            Some(next) => {
                events.push(Event::At(i + 1));
                Some(*next)
            }
            None => None,
        };
        events.extend([Event::At(i), Event::Target(*filter, next)]);
    }
    events.push(Event::Count);
    events
}

#[test]
fn null_arguments_log_once_and_do_nothing() {
    let model = Model::new(3);
    let mut logs = Vec::new();

    set_index(None::<&Model>, Some(1), 0, |f, p| logs.push((f, p)));
    // The source is checked first.
    set_index(None::<&Model>, None, 0, |f, p| logs.push((f, p)));
    set_index(Some(&model), None, 2, |f, p| logs.push((f, p)));

    assert_eq!(
        logs,
        [
            (SET_INDEX_FUNCTION, SOURCE_PARAMETER),
            (SET_INDEX_FUNCTION, SOURCE_PARAMETER),
            (SET_INDEX_FUNCTION, FILTER_PARAMETER),
        ]
    );
    // Nothing of the source was read.
    assert!(model.events().is_empty());
    assert!(!model.locked.get());
    assert_eq!(SET_INDEX_FUNCTION, c"obs_source_filter_set_index");
    assert_eq!(SOURCE_PARAMETER, c"source");
    assert_eq!(FILTER_PARAMETER, c"filter");
}

#[test]
fn an_unlisted_filter_moves_nothing() {
    for count in 0..=FILTERS {
        let model = Model::new(count);
        set_index(Some(&model), Some(OUTSIDER), 0, no_log);
        assert_eq!(model.list(), (0..count).collect::<Vec<_>>());
        model.assert_untargeted();
        assert_eq!(model.signals(), 0);
        assert!(!model.locked.get());
        // The whole list was looked in, under the lock: the count before
        // every entry, and one more to end the walk.
        let mut events = vec![Event::Lock];
        for at in 0..count {
            events.extend([Event::Count, Event::At(at)]);
        }
        events.extend([Event::Count, Event::Unlock]);
        assert_eq!(model.events(), events);
    }
}

#[test]
fn a_listed_filter_moves_to_the_index_given() {
    for count in 1..=FILTERS {
        for idx in 0..count {
            for index in 0..count {
                let model = Model::new(count);
                set_index(Some(&model), Some(idx), index, no_log);
                // The filter is found in place, moved to `index`, every
                // filter retargeted, the lock released and only then
                // `reorder_filters` signalled once.
                let mut events = vec![Event::Lock];
                for at in 0..=idx {
                    events.extend([Event::Count, Event::At(at)]);
                }
                events.push(Event::Move(idx, index));
                events.extend(retarget_events(&moved(count, idx, index)));
                events.extend([Event::Unlock, Event::Signal]);
                assert_eq!(model.events(), events);
                assert_eq!(model.list(), moved(count, idx, index));
                model.assert_retargeted();
                assert_eq!(model.signals(), 1);
                assert!(!model.locked.get());
            }
        }
    }
}

#[test]
fn a_move_onto_its_own_index_still_retargets_and_signals() {
    // The C moves the entry onto itself and retargets unconditionally, so a
    // caller asking for the index the filter already has still gets the
    // signal.
    let model = Model::new(4);
    set_index(Some(&model), Some(2), 2, no_log);
    assert_eq!(model.list(), [0, 1, 2, 3]);
    model.assert_retargeted();
    assert_eq!(model.signals(), 1);
}

#[test]
fn the_first_copy_of_a_filter_found_is_the_one_moved() {
    // `da_find()` returns the first entry holding the filter; the list may
    // hold more than one.
    let model = Model::new(3);
    model.list.borrow_mut()[2] = 0;
    set_index(Some(&model), Some(0), 1, no_log);
    assert_eq!(model.list(), [1, 0, 0]);
}

#[test]
fn an_index_at_or_past_the_count_moves_nothing() {
    // `da_move_item()` past `filters.num` reads and writes past the array
    // (#6511): the filter is found, then nothing is moved, retargeted or
    // signalled, and the lock is released.
    for count in 1..=FILTERS {
        for idx in 0..count {
            for index in [count, count + 1, FILTERS, usize::MAX - 1, usize::MAX] {
                let model = Model::new(count);
                set_index(Some(&model), Some(idx), index, no_log);
                let mut events = vec![Event::Lock];
                for at in 0..=idx {
                    events.extend([Event::Count, Event::At(at)]);
                }
                events.push(Event::Unlock);
                assert_eq!(model.events(), events, "{count} {idx} {index}");
                assert_eq!(model.list(), (0..count).collect::<Vec<_>>());
                model.assert_untargeted();
                assert_eq!(model.signals(), 0);
                assert!(!model.locked.get());
            }
        }
    }
}
