//! Tier 1: the registry of one object type (#7702). Creation order, the name
//! index and the neighbours a removal reports are checked against a plain list.
use obs_core::context_registry::{Neighbours, Place, Registry};
use proptest::prelude::*;

fn filled(names: &[&str]) -> Registry<usize> {
    let mut registry = Registry::default();
    for (handle, name) in names.iter().enumerate() {
        registry.insert(handle, Some(name.as_bytes()));
    }
    registry
}

fn all(registry: &Registry<usize>) -> Vec<usize> {
    registry.iter().collect()
}

fn named(registry: &Registry<usize>, name: &str) -> Vec<usize> {
    registry.named(name.as_bytes()).collect()
}

#[test]
fn the_newest_object_comes_first() {
    let mut registry = Registry::default();
    assert!(registry.is_empty());
    assert_eq!(registry.newest(), None);
    assert_eq!(registry.insert(7, Some(b"a")), None);
    assert_eq!(registry.insert(8, Some(b"b")), Some(7));
    assert_eq!(registry.insert(9, None), Some(8));
    assert_eq!(all(&registry), [9, 8, 7]);
    assert_eq!(registry.newest(), Some(9));
    assert_eq!(registry.older_than(9), Some(8));
    assert_eq!(registry.older_than(7), None);
    assert_eq!(registry.len(), 3);
}

#[test]
fn a_listed_handle_is_not_listed_twice() {
    let mut registry = filled(&["a", "b"]);
    registry.insert(0, Some(b"c"));
    assert_eq!(all(&registry), [1, 0]);
    assert_eq!(named(&registry, "a"), [0]);
    assert!(named(&registry, "c").is_empty());
}

#[test]
fn removal_reports_the_neighbours() {
    for (gone, newer, older) in [
        (2, None, Some(1)),
        (1, Some(2), Some(0)),
        (0, Some(1), None),
    ] {
        let mut registry = filled(&["a", "b", "c"]);
        assert_eq!(registry.remove(gone), Some(Neighbours { newer, older }));
        assert_eq!(registry.remove(gone), None, "a second removal does nothing");
        assert_eq!(registry.older_than(gone), None);
        assert_eq!(registry.len(), 2);
    }
}

#[test]
fn names_need_not_be_unique_and_match_exactly() {
    let mut registry = filled(&["x", "y", "x", "X", ""]);
    registry.insert(5, None);
    assert_eq!(named(&registry, "x"), [2, 0]);
    assert_eq!(named(&registry, "X"), [3]);
    assert_eq!(
        named(&registry, ""),
        [4],
        "a private object has no name here"
    );
    assert!(named(&registry, "xx").is_empty());
    registry.remove(2);
    assert_eq!(named(&registry, "x"), [0]);
}

#[test]
fn a_rename_keeps_the_place() {
    let mut registry = filled(&["a", "b", "b"]);
    assert!(registry.rename(0, Some(b"b")));
    assert_eq!(all(&registry), [2, 1, 0]);
    assert!(named(&registry, "a").is_empty());
    assert_eq!(
        named(&registry, "b"),
        [2, 1, 0],
        "newest first, not last renamed"
    );
    assert!(registry.rename(1, None));
    assert_eq!(named(&registry, "b"), [2, 0]);
    assert!(!registry.rename(9, Some(b"b")), "not listed");
    assert_eq!(named(&registry, "b"), [2, 0]);
}

#[derive(Clone, Copy, Debug)]
enum Op {
    Insert(usize, Option<&'static str>),
    Remove(usize),
    Rename(usize, Option<&'static str>),
}

fn op() -> impl Strategy<Value = Op> {
    let name = || proptest::option::weighted(0.8, prop::sample::select(vec!["", "a", "b", "A"]));
    prop_oneof![
        3 => (0..8_usize, name()).prop_map(|(h, n)| Op::Insert(h, n)),
        2 => (0..8_usize).prop_map(Op::Remove),
        2 => (0..8_usize, name()).prop_map(|(h, n)| Op::Rename(h, n)),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 256, failure_persistence: None, ..ProptestConfig::default() })]
    #[test]
    fn any_sequence_is_a_plain_list(ops in prop::collection::vec(op(), 0..64)) {
        let mut registry = Registry::default();
        // Newest first.
        let mut list: Vec<(usize, Option<&str>)> = Vec::new();
        for op in ops {
            match op {
                Op::Insert(handle, name) => {
                    prop_assert_eq!(
                        registry.insert(handle, name.map(str::as_bytes)),
                        list.first().map(|entry| entry.0)
                    );
                    if !list.iter().any(|entry| entry.0 == handle) {
                        list.insert(0, (handle, name));
                    }
                }
                Op::Remove(handle) => {
                    let at = list.iter().position(|entry| entry.0 == handle);
                    let expected = at.map(|at| Neighbours {
                        newer: at.checked_sub(1).map(|i| list[i].0),
                        older: list.get(at + 1).map(|entry| entry.0),
                    });
                    if let Some(at) = at {
                        list.remove(at);
                    }
                    prop_assert_eq!(registry.remove(handle), expected);
                }
                Op::Rename(handle, name) => {
                    let entry = list.iter_mut().find(|entry| entry.0 == handle);
                    prop_assert_eq!(
                        registry.rename(handle, name.map(str::as_bytes)),
                        entry.is_some()
                    );
                    if let Some(entry) = entry {
                        entry.1 = name;
                    }
                }
            }
            prop_assert_eq!(all(&registry), list.iter().map(|e| e.0).collect::<Vec<_>>());
            prop_assert_eq!(
                oldest_first(&registry),
                list.iter().rev().map(|e| e.0).collect::<Vec<_>>()
            );
            for name in ["", "a", "b", "A"] {
                let expected: Vec<_> =
                    list.iter().filter(|e| e.1 == Some(name)).map(|e| e.0).collect();
                prop_assert_eq!(named(&registry, name), expected);
            }
        }
    }
}

fn oldest_first(registry: &Registry<usize>) -> Vec<usize> {
    let mut place = Place::default();
    std::iter::from_fn(|| {
        let (at, handle) = registry.at(place)?;
        place = at.past();
        Some(handle)
    })
    .collect()
}

#[test]
fn a_place_outlives_its_object() {
    let mut registry = filled(&["a", "b", "c", "d"]);
    assert_eq!(oldest_first(&registry), [0, 1, 2, 3]);
    let (first, _) = registry.at(Place::default()).unwrap();
    let (second, handle) = registry.at(first.past()).unwrap();
    assert_eq!(handle, 1);
    registry.remove(1);
    assert_eq!(registry.at(second).map(|(_, h)| h), Some(2));
    registry.remove(2);
    registry.remove(3);
    assert_eq!(registry.at(second), None);
    registry.insert(1, Some(b"again"));
    assert_eq!(
        registry.at(second).map(|(_, h)| h),
        Some(1),
        "listed again: the newest"
    );
    assert_eq!(oldest_first(&registry), [0, 1]);
    assert_eq!(oldest_first(&Registry::default()), [0; 0]);
}
