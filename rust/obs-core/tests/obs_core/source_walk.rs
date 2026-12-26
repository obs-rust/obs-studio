//! Tier 1: the walks over the core's sources (#7702) while their callback
//! creates, removes, renames and releases sources.
use obs_core::context_registry::{Place, Registry};
use obs_core::source_walk::{Listed, Sources, each, each_alive, each_unlocked, next_alive};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

/// The sources and the strong references to each. As in libobs, the last
/// release takes the source out.
#[derive(Default)]
struct State {
    registry: Registry<u32>,
    refs: BTreeMap<u32, u32>,
    depth: u32,
    /// Sources whose last release ran with the mutex held by a walk.
    destroyed_locked: Vec<u32>,
    destroyed: Vec<u32>,
    /// The last release came from a callback, which holds the mutex anyway.
    in_callback: bool,
}

#[derive(Clone, Default)]
struct World(Rc<RefCell<State>>);

impl World {
    fn with(sources: u32) -> Self {
        let world = Self::default();
        (0..sources).for_each(|source| world.create(source));
        world
    }

    fn create(&self, source: u32) {
        let mut state = self.0.borrow_mut();
        state.registry.insert(source, Some(b"key"));
        state.refs.insert(source, 1);
    }

    fn release(&self, source: u32) {
        let mut state = self.0.borrow_mut();
        let refs = state.refs.get_mut(&source).expect("a known source");
        *refs = refs.checked_sub(1).expect("a reference to give back");
        if *refs == 0 {
            state.registry.remove(source);
            state.destroyed.push(source);
            if state.depth > 0 && !state.in_callback {
                state.destroyed_locked.push(source);
            }
        }
    }

    /// Listed, without a reference: its destroy has not taken it out yet.
    fn dying(&self, source: u32) {
        self.0.borrow_mut().refs.insert(source, 0);
    }

    fn refs(&self, source: u32) -> u32 {
        self.0.borrow().refs[&source]
    }

    /// What `walk` visits. `act` is the callback; its answer is only for `each`.
    fn visit(&self, alive: bool, mut act: impl FnMut(&Self, u32) -> bool) -> Vec<u32> {
        let mut seen = Vec::new();
        let mut call = |source| {
            assert!(self.0.borrow().depth > 0, "a callback without the mutex");
            seen.push(source);
            let before = std::mem::replace(&mut self.0.borrow_mut().in_callback, true);
            let answer = act(self, source);
            self.0.borrow_mut().in_callback = before;
            answer
        };
        let mut sources = self.clone();
        if alive {
            each_alive(&mut sources, |_, source| {
                call(source);
            });
        } else {
            each(&mut sources, |_, source| call(source));
        }
        seen
    }
}

impl World {
    /// What the walk without the mutex visits.
    fn visit_unlocked(&self, mut act: impl FnMut(&Self, u32) -> bool) -> Vec<u32> {
        let mut seen = Vec::new();
        each_unlocked(&mut self.clone(), |sources, source| {
            assert_eq!(sources.0.borrow().depth, 0, "a callback with the mutex");
            seen.push(source);
            act(self, source)
        });
        seen
    }
}

struct Strong(World, u32);

impl Drop for Strong {
    fn drop(&mut self) {
        self.0.release(self.1);
    }
}

impl Listed for World {
    type Source = u32;
    fn lock(&mut self) {
        self.0.borrow_mut().depth += 1;
    }
    fn unlock(&mut self) {
        self.0.borrow_mut().depth -= 1;
    }
    fn at(&mut self, place: Place) -> Option<(Place, u32)> {
        assert!(self.0.borrow().depth > 0, "a read without the mutex");
        self.0.borrow().registry.at(place)
    }
}

impl Sources for World {
    type Strong = Strong;
    fn strong(&mut self, source: u32) -> Option<Strong> {
        let mut state = self.0.borrow_mut();
        assert!(state.depth > 0, "a reference without the mutex");
        let refs = state.refs.get_mut(&source)?;
        (*refs > 0).then(|| *refs += 1)?;
        drop(state);
        Some(Strong(self.clone(), source))
    }
}

/// Every reference a walk took is back, and the mutex is free.
fn settled(world: &World) {
    let state = world.0.borrow();
    assert_eq!(state.depth, 0);
    assert!(state.refs.values().all(|&refs| refs <= 1));
    assert!(
        state.destroyed_locked.is_empty(),
        "destroyed under the mutex"
    );
}

#[test]
fn both_walks_go_from_the_oldest_to_the_newest() {
    for alive in [false, true] {
        let world = World::with(4);
        assert_eq!(world.visit(alive, |_, _| true), [0, 1, 2, 3]);
        settled(&world);
        assert!(World::default().visit(alive, |_, _| true).is_empty());
    }
}

#[test]
fn a_false_answer_stops_the_walk() {
    let world = World::with(4);
    assert_eq!(world.visit(false, |_, source| source < 1), [0, 1]);
    settled(&world);
}

#[test]
fn only_the_saving_walk_holds_a_reference() {
    let world = World::with(2);
    world.visit(false, |world, source| world.refs(source) == 1);
    let mut refs = Vec::new();
    world.visit(true, |world, source| {
        refs.push(world.refs(source));
        true
    });
    assert_eq!(refs, [2, 2]);
    settled(&world);
}

#[test]
fn only_the_saving_walk_passes_over_a_dying_source() {
    let world = World::with(3);
    world.dying(1);
    assert_eq!(world.visit(false, |_, _| true), [0, 1, 2]);
    assert_eq!(world.visit(true, |_, _| true), [0, 2]);
    settled(&world);
}

/// The last other reference goes in the callback. The saving walk still uses
/// the source, so its own reference is the last, and goes after the unlock.
#[test]
fn the_callback_drops_the_last_other_reference() {
    for alive in [false, true] {
        let world = World::with(3);
        let seen = world.visit(alive, |world, source| {
            world.release(source);
            assert_eq!(world.0.borrow().destroyed.contains(&source), !alive);
            true
        });
        assert_eq!(seen, [0, 1, 2]);
        settled(&world);
        assert_eq!(world.0.borrow().destroyed, [0, 1, 2]);
        assert!(world.0.borrow().registry.is_empty());
    }
}

/// The C follows a link of a source that is gone.
#[test]
fn the_callback_destroys_the_next_sources() {
    for alive in [false, true] {
        let world = World::with(5);
        let seen = world.visit(alive, |world, source| {
            if source == 0 {
                [1, 2, 4].iter().for_each(|&gone| world.release(gone));
            }
            true
        });
        assert_eq!(seen, [0, 3]);
        settled(&world);
    }
}

#[test]
fn the_callback_destroys_an_older_source() {
    for alive in [false, true] {
        let world = World::with(4);
        let seen = world.visit(alive, |world, source| {
            if source == 2 {
                world.release(0);
            }
            true
        });
        assert_eq!(seen, [0, 1, 2, 3]);
        settled(&world);
    }
}

/// A new source is the newest: it is visited, except by `each` when the
/// callback of the last source creates it, as with the C's links.
#[test]
fn the_callback_creates_a_source() {
    for (alive, during, expected) in [
        (false, 0, vec![0, 1, 9]),
        (false, 1, vec![0, 1]),
        (true, 0, vec![0, 1, 9]),
        (true, 1, vec![0, 1, 9]),
    ] {
        let world = World::with(2);
        let seen = world.visit(alive, |world, source| {
            if source == during {
                world.create(9);
            }
            true
        });
        assert_eq!(seen, expected, "alive {alive}, during {during}");
        settled(&world);
    }
}

#[test]
fn the_callback_renames_sources() {
    for alive in [false, true] {
        let world = World::with(3);
        let seen = world.visit(alive, |world, _| {
            let registry = &mut world.0.borrow_mut().registry;
            (0..3).for_each(|source| assert!(registry.rename(source, Some(b"other"))));
            true
        });
        assert_eq!(seen, [0, 1, 2]);
        settled(&world);
    }
}

#[test]
fn the_callback_walks_again() {
    for alive in [false, true] {
        let world = World::with(3);
        let mut inner = Vec::new();
        let seen = world.visit(alive, |world, source| {
            inner.push(world.visit(!alive, |world, _| {
                if source == 0 && world.0.borrow().refs[&2] > 0 {
                    world.release(2);
                }
                true
            }));
            true
        });
        assert_eq!(seen, [0, 1]);
        assert_eq!(inner.last().unwrap(), &[0, 1]);
    }
}

/// Everything goes, and a new source comes: it is visited when a next place
/// was chosen, wherever the registry starts again.
#[test]
fn the_callback_replaces_every_source() {
    let world = World::with(3);
    let seen = world.visit(false, |world, source| {
        if source == 1 {
            [0, 1, 2].iter().for_each(|&gone| world.release(gone));
            let registry = &mut world.0.borrow_mut().registry;
            *registry = Registry::starting_at(registry.end());
        }
        if source == 1 {
            world.create(9);
        }
        true
    });
    assert_eq!(seen, [0, 1, 9]);
    settled(&world);
}

// #8020: the walk that calls back without the mutex.

#[test]
fn an_unlocked_walk_goes_from_the_oldest_to_the_newest() {
    let world = World::with(4);
    let mut refs = Vec::new();
    let seen = world.visit_unlocked(|world, source| {
        refs.push([0, 1, 2, 3].map(|other| world.refs(other) - u32::from(other == source)));
        true
    });
    assert_eq!(seen, [0, 1, 2, 3]);
    // One reference, to the source of the call.
    assert_eq!(refs, [[1; 4]; 4]);
    settled(&world);
    assert!(World::default().visit_unlocked(|_, _| true).is_empty());
}

#[test]
fn an_unlocked_walk_stops_at_a_false_answer() {
    let world = World::with(4);
    assert_eq!(world.visit_unlocked(|_, source| source < 1), [0, 1]);
    settled(&world);
}

#[test]
fn next_alive_gives_a_reference_and_the_place_to_go_on_from() {
    let world = World::with(4);
    world.dying(1);
    let mut sources = world.clone();
    let mut from = Place::default();
    let mut seen = Vec::new();
    while let Some((next, source, strong)) = next_alive(&mut sources, from) {
        assert_eq!(world.0.borrow().depth, 0, "the mutex is still held");
        assert_eq!(world.refs(source), 2);
        drop(strong);
        assert_eq!(world.refs(source), 1);
        assert!(next.order() > from.order());
        seen.push(source);
        from = next;
    }
    assert_eq!(seen, [0, 2, 3]);

    // The end is no state of its own: a source that joins later is found.
    world.create(9);
    let (_, source, _strong) = next_alive(&mut sources, from).expect("the new source");
    assert_eq!(source, 9);
}

/// The walk's own reference is the last one. It goes without the mutex.
#[test]
fn an_unlocked_walk_drops_the_last_reference_after_the_callback() {
    let world = World::with(3);
    let seen = world.visit_unlocked(|world, source| {
        world.release(source);
        assert!(!world.0.borrow().destroyed.contains(&source));
        true
    });
    assert_eq!(seen, [0, 1, 2]);
    settled(&world);
    assert_eq!(world.0.borrow().destroyed, [0, 1, 2]);
}

#[test]
fn an_unlocked_walk_skips_what_left_before_its_turn() {
    let world = World::with(5);
    let seen = world.visit_unlocked(|world, source| {
        if source == 1 {
            [0, 2, 4].iter().for_each(|&gone| world.release(gone));
        }
        true
    });
    assert_eq!(seen, [0, 1, 3]);
    settled(&world);
}

/// As the C, the walk has no end of its own: it goes on while a callback adds a
/// source at each call.
#[test]
fn an_unlocked_walk_visits_every_source_that_is_added() {
    let world = World::with(2);
    let seen = world.visit_unlocked(|world, source| {
        if source < 6 {
            world.create(source + 2);
        }
        true
    });
    assert_eq!(seen, [0, 1, 2, 3, 4, 5, 6, 7]);
    settled(&world);
}

/// A rename keeps the place (an intentional difference for a canvas's list,
/// where the C moves the source to the end).
#[test]
fn an_unlocked_walk_visits_a_renamed_source_once() {
    let world = World::with(3);
    let seen = world.visit_unlocked(|world, _| {
        let registry = &mut world.0.borrow_mut().registry;
        (0..3).for_each(|source| assert!(registry.rename(source, Some(b"other"))));
        true
    });
    assert_eq!(seen, [0, 1, 2]);
    settled(&world);
}

#[test]
fn an_unlocked_walk_goes_on_after_every_source_was_replaced() {
    let world = World::with(3);
    let seen = world.visit_unlocked(|world, source| {
        if source == 1 {
            [0, 1, 2].iter().for_each(|&gone| world.release(gone));
            let registry = &mut world.0.borrow_mut().registry;
            let end = registry.end();
            // The walk still holds source 1.
            assert!(registry.contains(1));
            registry.remove(1);
            *registry = Registry::starting_at(end);
        }
        if source == 1 {
            world.create(9);
        }
        true
    });
    assert_eq!(seen, [0, 1, 9]);
}

#[test]
fn an_unlocked_walk_inside_another_one() {
    let world = World::with(3);
    let mut inner = Vec::new();
    let seen = world.visit_unlocked(|world, source| {
        inner.push(world.visit_unlocked(|world, _| {
            if world.refs(2) > 0 && source == 0 {
                world.release(2);
            }
            true
        }));
        true
    });
    assert_eq!(seen, [0, 1]);
    assert_eq!(inner, [[0, 1], [0, 1]]);
    settled(&world);
}
