//! Tier 1: the walk of `obs_enum_outputs()`, `obs_enum_encoders()` and
//! `obs_enum_services()` over a snapshot. `context_registry_parity` compares
//! the exports with the original C.
use obs_core::enum_contexts::walk;
use std::cell::RefCell;

/// Logs its release.
struct Reference<'a>(usize, &'a RefCell<Vec<usize>>);

impl Drop for Reference<'_> {
    fn drop(&mut self) {
        self.1.borrow_mut().push(self.0);
    }
}

#[test]
fn a_walk_releases_the_whole_snapshot_in_order_afterwards() {
    for (stop, expected) in [
        (None, vec![0, 1, 2]),
        (Some(1), vec![0, 1]),
        (Some(0), vec![0]),
    ] {
        let released = RefCell::new(Vec::new());
        let mut visited = Vec::new();
        let snapshot = (0..3).map(|i| Reference(i, &released)).collect();
        walk(snapshot, |object| {
            assert!(released.borrow().is_empty(), "released during the walk");
            visited.push(object.0);
            Some(object.0) != stop
        });
        assert_eq!(visited, expected);
        assert_eq!(*released.borrow(), [0, 1, 2]);
    }
}
