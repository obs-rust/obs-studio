//! Tier 1: a scene item's Rust-owned removed flag, active reference count and
//! user visibility (#7704), against a recording mirror.
use core::ffi::c_long;
use obs_scene::item_state::{ItemState, Mirror};
use std::sync::Mutex;

/// The C fields, as the mirror writes them, and every write in order.
#[derive(Default)]
struct Fields {
    removed: bool,
    refs: c_long,
    visible: bool,
    writes: Vec<&'static str>,
}

#[derive(Default)]
struct Recorder(Mutex<Fields>);

impl Recorder {
    fn with<R>(&self, f: impl FnOnce(&mut Fields) -> R) -> R {
        f(&mut self.0.lock().unwrap())
    }
}

impl Mirror for Recorder {
    fn removed(&self, removed: bool) {
        self.with(|f| {
            f.removed = removed;
            f.writes.push("removed");
        });
    }
    fn active_refs(&self, refs: c_long) {
        self.with(|f| {
            f.refs = refs;
            f.writes.push("refs");
        });
    }
    fn user_visible(&self, visible: bool) {
        self.with(|f| {
            f.visible = visible;
            f.writes.push("visible");
        });
    }
}

fn assert_mirrors(state: &ItemState, mirror: &Recorder) {
    mirror.with(|f| {
        assert_eq!(f.removed, state.removed(), "removed");
        assert_eq!(f.refs, state.active_refs(), "active_refs");
        assert_eq!(f.visible, state.user_visible(), "user_visible");
    });
}

#[test]
fn a_new_item_is_listed_visible_and_active_once_and_the_mirror_says_so() {
    let mirror = Recorder::default();
    let state = ItemState::new(&mirror);
    assert!(!state.removed());
    assert!(state.user_visible());
    assert_eq!(state.active_refs(), 1);
    assert_mirrors(&state, &mirror);
    mirror.with(|f| assert_eq!(f.writes, ["removed", "visible", "refs"]));
}

#[test]
fn every_change_is_mirrored_once() {
    let mirror = Recorder::default();
    let state = ItemState::new(&mirror);
    mirror.with(|f| f.writes.clear());

    assert_eq!(state.add_active_refs(1, &mirror), 2);
    assert_eq!(state.add_active_refs(-1, &mirror), 1);
    assert_eq!(state.add_active_refs(-1, &mirror), 0);
    assert_eq!(state.add_active_refs(-1, &mirror), -1);
    state.set_active_refs(1, &mirror);
    state.set_user_visible(false, &mirror);
    state.set_removed(&mirror);
    assert!(state.removed());
    assert!(!state.user_visible());
    assert_eq!(state.active_refs(), 1);
    assert_mirrors(&state, &mirror);
    mirror.with(|f| {
        assert_eq!(
            f.writes,
            ["refs", "refs", "refs", "refs", "refs", "visible", "removed"]
        );
    });
}

#[test]
fn the_count_wraps_at_the_width_of_a_c_long() {
    let mirror = Recorder::default();
    let state = ItemState::new(&mirror);
    state.set_active_refs(c_long::MAX, &mirror);
    assert_eq!(state.add_active_refs(1, &mirror), c_long::MIN);
    assert_eq!(state.add_active_refs(-1, &mirror), c_long::MAX);
    assert_mirrors(&state, &mirror);
}

#[test]
fn removed_stays_set() {
    let mirror = Recorder::default();
    let state = ItemState::new(&mirror);
    state.set_removed(&mirror);
    state.set_removed(&mirror);
    state.set_user_visible(true, &mirror);
    assert!(state.removed());
    assert_mirrors(&state, &mirror);
}

/// Shows, hides and active reference changes from several threads, as a
/// render, a save and the UI make them: the mirror ends equal to the state,
/// because each change writes both under one lock.
#[test]
fn concurrent_changes_leave_the_mirror_equal_to_the_state() {
    let mirror = Recorder::default();
    let state = ItemState::new(&mirror);
    std::thread::scope(|scope| {
        for thread in 0..4 {
            let (state, mirror) = (&state, &mirror);
            scope.spawn(move || {
                for step in 0..2000 {
                    match (thread + step) % 4 {
                        0 => {
                            state.add_active_refs(1, mirror);
                        }
                        1 => {
                            state.add_active_refs(-1, mirror);
                        }
                        2 => state.set_active_refs(c_long::from(step % 2 == 0), mirror),
                        _ => state.set_user_visible(step % 3 == 0, mirror),
                    }
                }
            });
        }
    });
    assert_mirrors(&state, &mirror);
}
