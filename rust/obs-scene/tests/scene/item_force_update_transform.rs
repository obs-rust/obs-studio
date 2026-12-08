//! Tier 1 mirrors test_sceneitem_force_update_transform.c. The C rebuild is
//! modeled: it computes nothing while deferred, and may mark the item dirty
//! again from its signal. Its real dispatch stays in Tier 2 and Tier 3.
use obs_scene::item_force_update_transform::{self as force, ForcedTransform};
use std::cell::{Cell, RefCell};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

#[derive(Default)]
struct Item {
    pending: Cell<bool>,
    defer: Cell<isize>,
    redirty: Cell<bool>,
    computed: Cell<usize>,
    calls: RefCell<Vec<&'static str>>,
}

impl ForcedTransform for Item {
    fn take_pending(&self) -> bool {
        self.calls.borrow_mut().push("take");
        self.pending.replace(false)
    }
    fn update_transform(&self) {
        self.calls.borrow_mut().push("update");
        assert!(
            !self.pending.get(),
            "the flag must clear before the rebuild"
        );
        if self.defer.get() > 0 {
            return;
        }
        self.computed.set(self.computed.get() + 1);
        if self.redirty.get() {
            self.pending.set(true);
        }
    }
}

#[test]
fn null_is_silent() {
    force::force(None::<&Item>);
}

#[test]
fn clean_item_does_nothing_and_dirty_item_rebuilds_once() {
    let item = Item::default();
    force::force(Some(&item));
    assert_eq!(item.computed.get(), 0);
    assert_eq!(*item.calls.borrow(), ["take"]);
    item.pending.set(true);
    force::force(Some(&item));
    assert!(!item.pending.get());
    assert_eq!(item.computed.get(), 1);
    force::force(Some(&item));
    assert_eq!(item.computed.get(), 1);
    assert_eq!(*item.calls.borrow(), ["take", "take", "update", "take"]);
}

#[test]
fn deferred_item_consumes_the_flag_without_computing() {
    let item = Item {
        pending: Cell::new(true),
        defer: Cell::new(2),
        ..Item::default()
    };
    force::force(Some(&item));
    assert!(!item.pending.get());
    assert_eq!(item.defer.get(), 2);
    assert_eq!(item.computed.get(), 0);
    item.defer.set(0);
    force::force(Some(&item));
    assert_eq!(item.computed.get(), 0, "the consumed flag is not restored");
    item.defer.set(-1);
    item.pending.set(true);
    force::force(Some(&item));
    assert_eq!(item.computed.get(), 1);
    assert_eq!(item.defer.get(), -1);
}

#[test]
fn a_rebuild_that_marks_the_item_dirty_again_keeps_it_dirty() {
    let item = Item {
        pending: Cell::new(true),
        redirty: Cell::new(true),
        ..Item::default()
    };
    force::force(Some(&item));
    assert!(item.pending.get());
    assert_eq!(item.computed.get(), 1);
    item.redirty.set(false);
    force::force(Some(&item));
    assert!(!item.pending.get());
    assert_eq!(item.computed.get(), 2);
    force::force(Some(&item));
    assert_eq!(item.computed.get(), 2);
}

#[test]
fn concurrent_callers_rebuild_a_dirty_item_once() {
    struct Shared(AtomicBool, AtomicUsize);
    impl ForcedTransform for Shared {
        fn take_pending(&self) -> bool {
            self.0.swap(false, Ordering::SeqCst)
        }
        fn update_transform(&self) {
            self.1.fetch_add(1, Ordering::SeqCst);
        }
    }
    for _ in 0..64 {
        let item = Shared(AtomicBool::new(true), AtomicUsize::new(0));
        std::thread::scope(|scope| {
            for _ in 0..4 {
                scope.spawn(|| force::force(Some(&item)));
            }
        });
        assert_eq!(item.1.load(Ordering::SeqCst), 1);
        assert!(!item.0.load(Ordering::SeqCst));
    }
}
