//! Tier 1 mirrors test_scene_prune_sources.c. The C walk is modeled: it
//! takes the removed items out of the scene in list order (groups included)
//! and hands each over with one reference. Its real dispatch stays in Tier 2
//! and Tier 3.
use obs_scene::scene_prune_sources::{self as prune, PruneScene};
use std::cell::{Cell, RefCell};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Call {
    Lock,
    Unlock,
    Walk,
    Release(u32),
}

#[derive(Default)]
struct Scene {
    locked: Cell<bool>,
    /// Items in walk order, with whether their source was removed.
    items: RefCell<Vec<(u32, bool)>>,
    calls: RefCell<Vec<Call>>,
    /// A release that runs another prune of the same scene (as a destroy
    /// handler may); the lock must be free by then.
    reenter: Cell<bool>,
}

impl PruneScene for Scene {
    type Item = u32;
    fn lock_video(&self) {
        assert!(!self.locked.replace(true), "the video lock is taken once");
        self.calls.borrow_mut().push(Call::Lock);
    }
    fn unlock_video(&self) {
        assert!(self.locked.replace(false), "unlock follows the lock");
        self.calls.borrow_mut().push(Call::Unlock);
    }
    fn walk(&self, removed: &mut Vec<u32>) {
        assert!(self.locked.get(), "the walk runs under the video lock");
        self.calls.borrow_mut().push(Call::Walk);
        self.items.borrow_mut().retain(|&(id, gone)| {
            if gone {
                removed.push(id);
            }
            !gone
        });
    }
    fn release(&self, item: u32) {
        assert!(!self.locked.get(), "items are released after the unlock");
        self.calls.borrow_mut().push(Call::Release(item));
        if self.reenter.replace(false) {
            prune::prune(self);
        }
    }
}

fn scene(items: &[(u32, bool)]) -> Scene {
    Scene {
        items: RefCell::new(items.to_vec()),
        ..Scene::default()
    }
}

#[test]
fn empty_scene_only_locks_and_walks() {
    let s = scene(&[]);
    prune::prune(&s);
    assert_eq!(*s.calls.borrow(), [Call::Lock, Call::Walk, Call::Unlock]);
}

#[test]
fn live_items_stay_in_order_and_nothing_is_released() {
    let s = scene(&[(1, false), (2, false), (3, false)]);
    prune::prune(&s);
    assert_eq!(*s.items.borrow(), [(1, false), (2, false), (3, false)]);
    assert_eq!(*s.calls.borrow(), [Call::Lock, Call::Walk, Call::Unlock]);
}

#[test]
fn removed_items_are_released_after_the_unlock_in_walk_order() {
    let s = scene(&[(1, true), (2, false), (3, true), (4, true), (5, false)]);
    prune::prune(&s);
    assert_eq!(*s.items.borrow(), [(2, false), (5, false)]);
    assert_eq!(
        *s.calls.borrow(),
        [
            Call::Lock,
            Call::Walk,
            Call::Unlock,
            Call::Release(1),
            Call::Release(3),
            Call::Release(4),
        ]
    );
}

#[test]
fn a_second_prune_finds_nothing() {
    let s = scene(&[(7, true), (8, false)]);
    prune::prune(&s);
    s.calls.borrow_mut().clear();
    prune::prune(&s);
    assert_eq!(*s.calls.borrow(), [Call::Lock, Call::Walk, Call::Unlock]);
}

#[test]
fn a_release_may_prune_the_same_scene_again() {
    let s = scene(&[(1, true), (2, true)]);
    s.reenter.set(true);
    prune::prune(&s);
    assert_eq!(
        *s.calls.borrow(),
        [
            Call::Lock,
            Call::Walk,
            Call::Unlock,
            Call::Release(1),
            Call::Lock,
            Call::Walk,
            Call::Unlock,
            Call::Release(2),
        ]
    );
}
