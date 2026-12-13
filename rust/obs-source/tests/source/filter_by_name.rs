//! Tier 1 mirrors of test_source_filter_by_name.c without FFI or unsafe
//! code.
use core::ffi::CStr;
use obs_source::filter_by_name::{
    FilterList, GET_FILTER_BY_NAME_FUNCTION, NAME_PARAMETER, SOURCE_PARAMETER, get_filter_by_name,
};
use std::cell::{Cell, RefCell};

/// The names a model source's filters carry, by filter id.
fn stored_names() -> [&'static CStr; 6] {
    [c"alpha", c"beta", c"gamma", c"delta", c"epsilon", c"zeta"]
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Event {
    Lock,
    Count,
    At(usize),
    Name(usize),
    Ref(usize),
    Unlock,
}

/// A model source: its list holds filter ids, each named after its index in
/// [`stored_names()`], and every read is recorded in order.
struct Model {
    list: RefCell<Vec<usize>>,
    /// `filters.num`, apart from the array as in the C.
    num: Cell<usize>,
    /// Each filter's `context.name`; `None` is a NULL name.
    names: RefCell<Vec<Option<&'static CStr>>>,
    /// The filters `get_ref` refused, as `obs_source_get_ref()` does for a
    /// source with no reference to give.
    refusals: RefCell<Vec<usize>>,
    locked: Cell<bool>,
    events: RefCell<Vec<Event>>,
}

impl Model {
    /// A source listing the first `count` filters.
    fn new(count: usize) -> Self {
        Self {
            list: RefCell::new((0..count).collect()),
            num: Cell::new(count),
            names: RefCell::new(stored_names().iter().copied().map(Some).collect()),
            refusals: RefCell::new(Vec::new()),
            locked: Cell::new(false),
            events: RefCell::new(Vec::new()),
        }
    }
    fn push(&self, event: Event) {
        self.events.borrow_mut().push(event);
    }
    /// The events of the last call (everything since `from`).
    fn events_since(&self, from: usize) -> Vec<Event> {
        self.events.borrow()[from..].to_vec()
    }
    /// The filters `get_ref` refused so far.
    fn refusals(&self) -> Vec<usize> {
        self.refusals.borrow().clone()
    }
    fn len(&self) -> usize {
        self.events.borrow().len()
    }
}

impl FilterList for Model {
    type Filter = usize;
    fn lock(&self) {
        assert!(!self.locked.replace(true), "locked twice");
        self.push(Event::Lock);
    }
    fn count(&self) -> usize {
        assert!(self.locked.get());
        self.push(Event::Count);
        self.num.get()
    }
    fn filter(&self, index: usize) -> usize {
        assert!(self.locked.get());
        self.push(Event::At(index));
        self.list.borrow()[index]
    }
    fn name(&self, filter: usize) -> Option<&CStr> {
        assert!(self.locked.get());
        self.push(Event::Name(filter));
        self.names.borrow()[filter]
    }
    fn get_ref(&self, filter: usize) -> Option<usize> {
        assert!(self.locked.get());
        self.push(Event::Ref(filter));
        (!self.refusals.borrow().contains(&filter)).then_some(filter)
    }
    fn unlock(&self) {
        assert!(self.locked.replace(false), "unlocked while not locked");
        self.push(Event::Unlock);
    }
}

fn no_log(function: &'static CStr, parameter: &'static CStr) {
    panic!("logged {function:?}: {parameter:?}");
}

/// The reads one walk of `count` filters takes to reach `index`: the count
/// before every entry, the entry, its name.
fn walk_events(index: usize) -> Vec<Event> {
    let mut events = vec![Event::Lock];
    for at in 0..=index {
        events.extend([Event::Count, Event::At(at), Event::Name(at)]);
    }
    events.extend([Event::Ref(index), Event::Unlock]);
    events
}

#[test]
fn null_arguments_log_once_and_return() {
    let model = Model::new(3);
    let mut logs = Vec::new();

    // The source is checked first.
    get_filter_by_name(None::<&Model>, None, |f, p| logs.push((f, p)));
    get_filter_by_name(None::<&Model>, Some(c"alpha"), |f, p| logs.push((f, p)));
    get_filter_by_name(Some(&model), None, |f, p| logs.push((f, p)));

    assert_eq!(
        logs,
        [
            (GET_FILTER_BY_NAME_FUNCTION, SOURCE_PARAMETER),
            (GET_FILTER_BY_NAME_FUNCTION, SOURCE_PARAMETER),
            (GET_FILTER_BY_NAME_FUNCTION, NAME_PARAMETER),
        ]
    );
    // Nothing of the source was read.
    assert_eq!(model.len(), 0);
    assert!(!model.locked.get());
    assert_eq!(
        GET_FILTER_BY_NAME_FUNCTION,
        c"obs_source_get_filter_by_name"
    );
    assert_eq!(SOURCE_PARAMETER, c"source");
    assert_eq!(NAME_PARAMETER, c"name");
}

#[test]
fn get_filter_by_name_walks_first_to_last_under_the_lock() {
    let model = Model::new(6);
    for (index, name) in stored_names().iter().enumerate() {
        let from = model.len();
        assert_eq!(
            get_filter_by_name(Some(&model), Some(name), no_log),
            Some(index)
        );
        // One count read before every entry, the entry read, its name
        // compared, the first match taken a reference and the lock released.
        assert_eq!(model.events_since(from), walk_events(index));
        assert!(!model.locked.get());
    }
    // No reference was refused.
    assert!(model.refusals().is_empty());
}

#[test]
fn no_match_returns_null_after_walking_the_list() {
    let model = Model::new(4);
    assert_eq!(
        get_filter_by_name(Some(&model), Some(c"omega"), no_log),
        None
    );
    let mut events = vec![Event::Lock];
    for at in 0..4 {
        events.extend([Event::Count, Event::At(at), Event::Name(at)]);
    }
    // The count is read once more to end the loop.
    events.extend([Event::Count, Event::Unlock]);
    assert_eq!(model.events_since(0), events);
    // No reference was taken.
    assert!(!events.iter().any(|e| matches!(e, Event::Ref(_))));

    // An empty list asks for the count once.
    let empty = Model::new(0);
    assert_eq!(
        get_filter_by_name(Some(&empty), Some(c"alpha"), no_log),
        None
    );
    assert_eq!(
        empty.events_since(0),
        [Event::Lock, Event::Count, Event::Unlock]
    );
}

#[test]
fn the_first_match_wins() {
    let model = Model::new(4);
    // Two filters share a name: the one stored first is returned, and the
    // walk stops there.
    model.names.borrow_mut()[2] = Some(c"beta");
    assert_eq!(
        get_filter_by_name(Some(&model), Some(c"beta"), no_log),
        Some(1)
    );
    assert_eq!(model.events_since(0), walk_events(1));
}

#[test]
fn a_filter_with_no_reference_to_give_is_null() {
    // `obs_source_get_ref()` is NULL when the filter has no reference to
    // give; the walk stops there anyway, as the C's break does.
    let model = Model::new(4);
    *model.refusals.borrow_mut() = vec![2];
    assert_eq!(
        get_filter_by_name(Some(&model), Some(c"gamma"), no_log),
        None
    );
    assert_eq!(model.events_since(0), walk_events(2));
    assert!(!model.locked.get());
}

#[test]
fn a_filter_with_no_name_never_matches() {
    // The C compares the stored name with `strcmp()`, which a NULL name
    // crashes; the port never matches it (the documented difference).
    let model = Model::new(3);
    model.names.borrow_mut()[1] = None;
    assert_eq!(
        get_filter_by_name(Some(&model), Some(c"beta"), no_log),
        None
    );
    assert_eq!(model.events_since(0).last(), Some(&Event::Unlock));
    assert!(!model.locked.get());
}

#[test]
fn the_count_is_read_before_every_entry_and_entries_when_visited() {
    // The count is read again before every entry, so a count that shrinks
    // ends the walk there, as the C's loop condition did.
    struct Shrinking {
        model: Model,
        counts: Cell<usize>,
    }
    impl FilterList for Shrinking {
        type Filter = usize;
        fn lock(&self) {
            self.model.lock();
        }
        fn count(&self) -> usize {
            let count = self.model.count();
            if self.counts.replace(self.counts.get() + 1) == 0 {
                // After the first read, one entry is all that is left.
                self.model.num.set(1);
            }
            count
        }
        fn filter(&self, index: usize) -> usize {
            self.model.filter(index)
        }
        fn name(&self, filter: usize) -> Option<&CStr> {
            self.model.name(filter)
        }
        fn get_ref(&self, filter: usize) -> Option<usize> {
            self.model.get_ref(filter)
        }
        fn unlock(&self) {
            self.model.unlock();
        }
    }
    let shrinking = Shrinking {
        model: Model::new(4),
        counts: Cell::new(0),
    };
    assert_eq!(
        get_filter_by_name(Some(&shrinking), Some(c"zeta"), no_log),
        None
    );
    // Two counts: the first walked entry 0, the second ended the walk.
    assert_eq!(shrinking.counts.get(), 2);
    assert_eq!(shrinking.model.events_since(0).last(), Some(&Event::Unlock));
    assert!(!shrinking.model.locked.get());

    // An entry's name rewritten behind the walk is compared as it is now.
    let model = Model::new(4);
    model.names.borrow_mut()[3] = Some(c"alpha");
    assert_eq!(
        get_filter_by_name(Some(&model), Some(c"alpha"), no_log),
        Some(0)
    );
}
