//! Tier 1 mirrors test_source_filter_backup.c and
//! test_source_filter_backup_snapshot.c through the safe backup API.
use obs_source::filter_backup::{Backend, backup};
use std::mem::take;
use std::rc::{Rc, Weak};

#[derive(Clone, Debug, PartialEq)]
struct Record {
    name: String,
    id: String,
    versioned_id: String,
    uuid: String,
    enabled: bool,
    marker: usize,
    ordinal: usize,
}

#[derive(Default)]
struct Source {
    filters: Vec<Rc<Record>>,
    locked: bool,
    order: String,
    events: Vec<&'static str>,
    saved: Vec<Weak<Record>>,
    /// What the first save does to the list.
    change: Option<fn(&mut Vec<Rc<Record>>)>,
}

fn record(index: usize) -> Record {
    Record {
        name: ["alpha", "beta", "gamma"][index].into(),
        id: "backup_filter".into(),
        versioned_id: "backup_filter".into(),
        uuid: format!("uuid-{index}"),
        enabled: index != 0,
        marker: 10 + index,
        ordinal: 0,
    }
}

impl Backend for Source {
    type Array = Vec<Rc<Record>>;
    type Filter = Rc<Record>;
    type Saved = Rc<Record>;

    fn create_array(&mut self) -> Self::Array {
        assert!(!self.locked);
        self.events.push("create");
        Vec::new()
    }
    fn lock(&mut self) {
        assert!(!self.locked);
        self.locked = true;
        self.events.push("lock");
    }
    fn count(&self) -> usize {
        assert!(self.locked);
        self.filters.len()
    }
    fn get_ref(&mut self, index: usize) -> Option<Self::Filter> {
        assert!(self.locked);
        self.events.push("ref");
        // A filter without a UUID stands for one that is being destroyed.
        let filter = &self.filters[index];
        (!filter.uuid.is_empty()).then(|| Rc::clone(filter))
    }
    fn save(&mut self, filter: &Self::Filter) -> Self::Saved {
        assert!(!self.locked);
        self.events.push("save");
        let mut saved = Record::clone(filter);
        self.order.push(saved.name.chars().next().unwrap());
        saved.ordinal = self.order.len();
        let saved = Rc::new(saved);
        self.saved.push(Rc::downgrade(&saved));
        if let Some(change) = self.change.take() {
            change(&mut self.filters);
        }
        saved
    }
    fn push(&mut self, array: &mut Self::Array, saved: &Self::Saved) {
        assert!(!self.locked);
        self.events.push("push");
        array.push(Rc::clone(saved));
    }
    fn release(&mut self, saved: Self::Saved) {
        assert!(!self.locked);
        self.events.push("release");
        assert_eq!(Rc::strong_count(&saved), 2);
        drop(saved);
    }
    fn release_filter(&mut self, filter: Self::Filter) {
        assert!(!self.locked);
        self.events.push("release filter");
        drop(filter);
    }
    fn unlock(&mut self) {
        assert!(self.locked);
        self.events.push("unlock");
        self.locked = false;
    }
}

fn no_log(_: &str) {
    panic!("a live source must not log");
}

#[test]
fn test_source_filter_backup_null_source_is_rejected() {
    let mut messages = Vec::new();
    assert!(backup::<Source>(None, |message| messages.push(message)).is_none());
    assert_eq!(
        messages,
        ["obs_source_backup_filters: Null 'source' parameter"]
    );
}

#[test]
fn test_source_filter_backup_empty_backups_are_owned_arrays() {
    let mut source = Source::default();
    let mut first = backup(Some(&mut source), no_log).unwrap();
    let second = backup(Some(&mut source), no_log).unwrap();
    assert!(first.is_empty());
    assert!(second.is_empty());
    first.push(Rc::new(record(0)));
    assert_eq!(first.len(), 1);
    assert!(second.is_empty());
    assert!(source.filters.is_empty());
    assert!(!source.locked);
    assert_eq!(
        source.events,
        ["create", "lock", "unlock", "create", "lock", "unlock"]
    );
}

fn check_populated_backup(count: usize) {
    let mut source = Source {
        filters: (0..count).rev().map(record).map(Rc::new).collect(),
        ..Source::default()
    };
    let array = backup(Some(&mut source), no_log).unwrap();
    assert_eq!(array.len(), count);
    assert_eq!(source.order, if count == 1 { "a" } else { "gba" });
    assert_eq!(source.saved.len(), count);
    assert!(!source.locked);
    let held = Rc::clone(&array[0]);
    for (i, entry) in array.iter().enumerate() {
        let index = count - i - 1;
        let mut expected = record(index);
        assert_eq!(*source.filters[i], expected);
        // The backup gave its reference back.
        assert_eq!(Rc::strong_count(&source.filters[i]), 1);
        expected.ordinal = i + 1;
        assert_eq!(**entry, expected);
    }
    let mut expected_events = vec!["create", "lock"];
    expected_events.extend(vec!["ref"; count]);
    expected_events.push("unlock");
    for _ in 0..count {
        expected_events.extend(["save", "push", "release", "release filter"]);
    }
    assert_eq!(source.events, expected_events);
    drop(source);
    assert_eq!(array.last().unwrap().name, "alpha");
    drop(array);
    assert_eq!(held.name, record(count - 1).name);
    assert_eq!(held.marker, 10 + count - 1);
}

#[test]
fn test_source_filter_backup_singleton_backup() {
    check_populated_backup(1);
}

#[test]
fn test_source_filter_backup_forward_order_and_ownership() {
    check_populated_backup(3);
}

#[test]
fn test_source_filter_backup_releases_temporary_references() {
    let mut source = Source {
        filters: vec![Rc::new(record(0))],
        ..Source::default()
    };
    for _ in 0..2 {
        let array = backup(Some(&mut source), no_log).unwrap();
        assert_eq!(array.len(), 1);
        assert_eq!(Rc::strong_count(&array[0]), 1);
        drop(array);
        assert!(source.saved.iter().all(|saved| saved.upgrade().is_none()));
        assert!(!source.locked);
    }
}

/// Three filters, and what the first save does to their list.
fn backup_while(change: fn(&mut Vec<Rc<Record>>)) -> (Source, Vec<Weak<Record>>) {
    let mut source = Source {
        filters: (0..3).rev().map(record).map(Rc::new).collect(),
        change: Some(change),
        ..Source::default()
    };
    let filters = source.filters.iter().map(Rc::downgrade).collect();
    let array = backup(Some(&mut source), no_log).unwrap();
    let names: Vec<_> = array.iter().map(|entry| entry.name.as_str()).collect();
    assert_eq!(names, ["gamma", "beta", "alpha"]);
    assert_eq!(source.order, "gba");
    assert!(!source.locked);
    (source, filters)
}

#[test]
fn a_filter_added_during_a_save_is_not_in_the_backup() {
    let (source, _) = backup_while(|filters| filters.insert(0, Rc::new(record(1))));
    assert_eq!(source.filters.len(), 4);
}

#[test]
fn a_reorder_during_a_save_does_not_change_the_backup() {
    let (source, _) = backup_while(|filters| filters.reverse());
    assert_eq!(source.filters[0].name, "alpha");
}

#[test]
fn filters_removed_during_a_save_are_saved_and_then_released() {
    let (source, filters) = backup_while(|filters| drop(take(filters)));
    assert!(source.filters.is_empty());
    assert!(filters.iter().all(|filter| filter.upgrade().is_none()));
}

#[test]
fn a_filter_that_is_being_destroyed_is_left_out() {
    let mut dying = record(1);
    dying.uuid.clear();
    let mut source = Source {
        filters: vec![Rc::new(record(2)), Rc::new(dying), Rc::new(record(0))],
        ..Source::default()
    };
    let array = backup(Some(&mut source), no_log).unwrap();
    assert_eq!(array.len(), 2);
    assert_eq!(source.order, "ga");
}
