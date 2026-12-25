//! Tier 1: `reorder_filter_targets()`, the cases of
//! test_source_reorder_filter_targets.c without FFI or unsafe code.
use obs_source::filter_targets::{FilterTargets, reorder_filter_targets};
use std::cell::RefCell;

/// The most filters a list gets here.
const FILTERS: usize = 7;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Event {
    Count,
    At(usize),
    /// A filter and its new target (`None`: the source).
    Target(usize, Option<usize>),
}

/// A source whose list holds filter ids; each filter's target starts as
/// `Untouched`.
struct Chain {
    list: Vec<usize>,
    targets: RefCell<[Slot; FILTERS]>,
    events: RefCell<Vec<Event>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Slot {
    Untouched,
    Source,
    Filter(usize),
}

impl Chain {
    fn new(list: &[usize]) -> Self {
        Self {
            list: list.to_vec(),
            targets: RefCell::new([Slot::Untouched; FILTERS]),
            events: RefCell::new(Vec::new()),
        }
    }

    fn targets(&self) -> [Slot; FILTERS] {
        *self.targets.borrow()
    }

    fn writes(&self) -> usize {
        self.events
            .borrow()
            .iter()
            .filter(|event| matches!(event, Event::Target(..)))
            .count()
    }
}

impl FilterTargets for Chain {
    type Filter = usize;
    fn count(&self) -> usize {
        self.events.borrow_mut().push(Event::Count);
        self.list.len()
    }
    fn filter(&self, index: usize) -> usize {
        self.events.borrow_mut().push(Event::At(index));
        self.list[index]
    }
    fn set_target(&self, filter: usize, target: Option<usize>) {
        self.events.borrow_mut().push(Event::Target(filter, target));
        self.targets.borrow_mut()[filter] = target.map_or(Slot::Source, Slot::Filter);
    }
}

/// Every listed filter targets the next one, the last one the source.
fn assert_retargeted(chain: &Chain) {
    let targets = chain.targets();
    for (i, &filter) in chain.list.iter().enumerate() {
        let expected = chain
            .list
            .get(i + 1)
            .map_or(Slot::Source, |&next| Slot::Filter(next));
        assert_eq!(targets[filter], expected, "list {:?}, slot {i}", chain.list);
    }
}

#[test]
fn no_filters_writes_no_target() {
    let chain = Chain::new(&[]);
    reorder_filter_targets(&chain);
    assert_eq!(*chain.events.borrow(), [Event::Count]);
    assert_eq!(chain.targets(), [Slot::Untouched; FILTERS]);
}

#[test]
fn one_filter_targets_the_source() {
    let chain = Chain::new(&[3]);
    reorder_filter_targets(&chain);
    let mut expected = [Slot::Untouched; FILTERS];
    expected[3] = Slot::Source;
    assert_eq!(chain.targets(), expected);
}

#[test]
fn three_filters_target_the_next_and_the_last_the_source() {
    let chain = Chain::new(&[1, 2, 0]);
    reorder_filter_targets(&chain);
    let mut expected = [Slot::Untouched; FILTERS];
    expected[1] = Slot::Filter(2);
    expected[2] = Slot::Filter(0);
    expected[0] = Slot::Source;
    assert_eq!(chain.targets(), expected);
}

#[test]
fn targets_are_written_from_the_last_filter_to_the_first() {
    let chain = Chain::new(&[4, 5, 6]);
    reorder_filter_targets(&chain);
    // The entries after a filter are read again to see whether it is listed
    // twice.
    assert_eq!(
        *chain.events.borrow(),
        [
            Event::Count,
            Event::At(2),
            Event::Target(6, None),
            Event::At(1),
            Event::At(2),
            Event::Target(5, Some(6)),
            Event::At(0),
            Event::At(1),
            Event::At(2),
            Event::Target(4, Some(5)),
        ]
    );
}

/// A size query follows the targets without the lock (#7921): after every
/// single write, the way from each filter must end at the source.
#[test]
fn no_write_makes_a_circle() {
    fn ends(targets: &[Slot; FILTERS], list: &[usize]) -> bool {
        list.iter().all(|&start| {
            let mut at = start;
            for _ in 0..=FILTERS {
                match targets[at] {
                    Slot::Filter(next) => at = next,
                    Slot::Source => return true,
                    Slot::Untouched => return false,
                }
            }
            false
        })
    }
    fn each(prefix: &mut Vec<usize>, len: usize, f: &mut dyn FnMut(&[usize])) {
        if prefix.len() == len {
            f(prefix);
            return;
        }
        for id in 0..4 {
            prefix.push(id);
            each(prefix, len, f);
            prefix.pop();
        }
    }
    // Every order of four entries, also with filters listed twice, after
    // every other order of the same filters.
    let mut lists = Vec::new();
    each(&mut Vec::new(), 4, &mut |list| lists.push(list.to_vec()));
    let sorted = |list: &[usize]| {
        let mut list = list.to_vec();
        list.sort_unstable();
        list
    };
    let mut moves = 0;
    for old in &lists {
        let before = Chain::new(old);
        reorder_filter_targets(&before);
        assert!(ends(&before.targets(), old), "{old:?}");
        for new in lists.iter().filter(|new| sorted(new) == sorted(old)) {
            let chain = Chain::new(new);
            reorder_filter_targets(&chain);
            let mut targets = before.targets();
            for event in chain.events.borrow().iter() {
                if let Event::Target(filter, target) = event {
                    targets[*filter] = target.map_or(Slot::Source, Slot::Filter);
                    assert!(ends(&targets, new), "{old:?} to {new:?}: {targets:?}");
                }
            }
            moves += 1;
        }
    }
    assert!(moves > 1000, "{moves}");
}

#[test]
fn every_permutation_is_retargeted_once_per_filter() {
    fn each(prefix: &mut Vec<usize>, len: usize, f: &mut dyn FnMut(&[usize])) {
        if prefix.len() == len {
            f(prefix);
            return;
        }
        for id in 0..FILTERS {
            if !prefix.contains(&id) {
                prefix.push(id);
                each(prefix, len, f);
                prefix.pop();
            }
        }
    }
    for len in 0..=4 {
        each(&mut Vec::new(), len, &mut |list| {
            let chain = Chain::new(list);
            reorder_filter_targets(&chain);
            assert_retargeted(&chain);
            assert_eq!(chain.writes(), list.len());
            let untouched = chain
                .targets()
                .iter()
                .filter(|slot| **slot == Slot::Untouched)
                .count();
            assert_eq!(untouched, FILTERS - list.len());
        });
    }
}

#[test]
fn a_filter_listed_twice_keeps_the_target_of_its_last_place() {
    // As after a restore of two filters with one name.
    let chain = Chain::new(&[0, 1, 0]);
    reorder_filter_targets(&chain);
    assert_eq!(
        chain
            .events
            .borrow()
            .iter()
            .filter_map(|event| match event {
                Event::Target(filter, target) => Some((*filter, *target)),
                _ => None,
            })
            .collect::<Vec<_>>(),
        [(0, None), (1, Some(0))]
    );
    assert_eq!(chain.targets()[0], Slot::Source);
    assert_eq!(chain.targets()[1], Slot::Filter(0));
}
