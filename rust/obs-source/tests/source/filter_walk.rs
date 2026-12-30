//! Tier 1: the walks over a source's filters, without a source.
use obs_source::filter_walk::{Ended, Walks};

fn ended(changed: bool, parked: &[u32]) -> Ended<u32> {
    Ended {
        changed,
        parked: parked.to_vec(),
    }
}

#[test]
fn without_a_walk_a_filter_is_released_at_once() {
    let mut walks = Walks::default();
    assert_eq!(walks.release(1), Some(1));
    let begun = walks.begin();
    assert_eq!(walks.end(begun), ended(false, &[]));
    assert_eq!(walks.release(2), Some(2));
}

#[test]
fn a_walk_keeps_the_filters_that_leave_until_it_ends() {
    let mut walks = Walks::default();
    let begun = walks.begin();
    for filter in [7, 3, 5] {
        walks.left();
        assert_eq!(walks.release(filter), None);
    }
    assert_eq!(walks.end(begun), ended(true, &[7, 3, 5]));
    // Each is given back once.
    let begun = walks.begin();
    assert_eq!(walks.end(begun), ended(false, &[]));
}

#[test]
fn only_the_last_of_several_walks_gives_the_filters_back() {
    let mut walks = Walks::default();
    let outer = walks.begin();
    walks.left();
    assert_eq!(walks.release(1), None);
    let inner = walks.begin();
    walks.left();
    assert_eq!(walks.release(2), None);
    // In either order: these two end as they began.
    assert_eq!(walks.end(outer), ended(true, &[]));
    assert_eq!(walks.release(3), None);
    assert_eq!(walks.end(inner), ended(true, &[1, 2, 3]));
}

#[test]
fn a_walk_sees_only_the_changes_after_its_begin() {
    let mut walks = Walks::<u32>::default();
    let outer = walks.begin();
    walks.left();
    let inner = walks.begin();
    assert_eq!(walks.end(inner), ended(false, &[]));
    assert_eq!(walks.end(outer), ended(true, &[]));
}
