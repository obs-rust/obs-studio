//! The walks over the core's sources that run a callback (#7702).
//!
//! All go in creation order. [`each`] and [`each_alive`] hold the sources' mutex
//! for the whole walk; it is recursive, so a callback can create, remove, rename
//! and release sources. [`each_unlocked`] runs its callback without it. A walk
//! keeps a [`Place`] and no link of a source: whatever the callback takes out,
//! the next step starts from the registry.
//!
//! - [`each`] is uthash's `HASH_ITER`, as `obs_enum_all_sources()` has it: the
//!   next place is chosen before the callback, so a source created during the
//!   callback of the last one is not visited. It takes no reference and visits
//!   a source that has none left: the C API shows both, and an existing C test
//!   checks them.
//! - [`each_alive`] is the walk of `obs_save_sources_filtered()`: the next
//!   source is chosen after the callback. It holds a reference to each source
//!   it visits, passes over one that has none left, and gives the references
//!   back after the unlock. One of them can be the last: that destroys the
//!   source, which must not run with the mutex held.
//!
//! - [`each_unlocked`] is `obs_enum_sources()` (#8020), one [`next_alive`] after
//!   the other. A callback may lock a scene, and code that has a scene locked
//!   may use the list of sources, so the callback must not run with the mutex.
//!   The walk holds one reference at a time, to the source of the call, and
//!   gives it back without the mutex, because it can be the last. A source that
//!   leaves the list before its turn is not visited; one that joins is, also by
//!   another thread. So the walk has no bound, as the C's: it does not end while
//!   each callback creates a source.
//!
//! # Why a dying source is still valid memory
//!
//! [`each`] hands out a source whose last reference may be gone. It is not
//! freed while it is listed, and it stays listed while the walk holds the
//! mutex, unless the callback itself takes it out:
//!
//! - Only `obs_source_destroy_defer()` frees a source. Only
//!   `obs_source_destroy()` queues it, once (`destroying`), and only after
//!   `obs_context_data_remove_uuid()` took the source out under this mutex.
//!   A last release, a failed create and the shutdown in `obs_free_data()` all
//!   go through `obs_source_destroy()`. So another thread's destroy waits at
//!   the removal until the walk ends.
//! - A callback can take sources out itself, on the walking thread: the one it
//!   is given, or others. The destruction thread may then free them before the
//!   walk ends. (`obs_context_wait()` in the free is no guard: a scene that
//!   moved to another canvas has that canvas's mutex.) So neither walk uses a
//!   source after its callback, unless it holds a reference to it.
//! - The control block with the counts lives as long as the source is listed:
//!   `obs_source_release()` gives its reference on the block back after the
//!   destroy returned, and `obs_free_data()` holds every block for its walks.
//! - The registry does not outlive the core: `obs_free_data()` drains the
//!   destruction queue after its last walk, before it destroys the mutex.

#![deny(
    clippy::arithmetic_side_effects,
    clippy::as_conversions,
    clippy::indexing_slicing,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::todo,
    clippy::unimplemented,
    clippy::unreachable
)]

use crate::context_registry::Place;

/// The core's sources, as a walk sees them.
pub trait Listed {
    /// A listed source, by identity.
    type Source: Copy;
    fn lock(&mut self);
    fn unlock(&mut self);
    /// The oldest source at `place` or after it.
    fn at(&mut self, place: Place) -> Option<(Place, Self::Source)>;
}

/// Sources whose references a walk can hold.
pub trait Sources: Listed {
    /// A strong reference, given back when dropped.
    type Strong;
    /// A reference to a listed source; `None` when it has none left.
    fn strong(&mut self, source: Self::Source) -> Option<Self::Strong>;
}

/// The oldest source at `from` or after it that has a reference left, with one
/// more, and the place to go on from. The mutex is held only inside.
pub fn next_alive<S: Sources>(
    sources: &mut S,
    from: Place,
) -> Option<(Place, S::Source, S::Strong)> {
    sources.lock();
    let mut found = None;
    let mut entry = sources.at(from);
    while let Some((place, source)) = entry {
        if let Some(strong) = sources.strong(source) {
            found = Some((place.past(), source, strong));
            break;
        }
        entry = sources.at(place.past());
    }
    sources.unlock();
    found
}

/// Visit every source that still has a reference, without the mutex, until
/// `visit` answers false.
pub fn each_unlocked<S: Sources>(
    sources: &mut S,
    mut visit: impl FnMut(&mut S, S::Source) -> bool,
) {
    let mut from = Place::default();
    while let Some((next, source, strong)) = next_alive(sources, from) {
        let goes_on = visit(sources, source);
        drop(strong);
        if !goes_on {
            break;
        }
        from = next;
    }
}

/// Visit every source until `visit` answers false.
pub fn each<S: Listed>(sources: &mut S, mut visit: impl FnMut(&mut S, S::Source) -> bool) {
    sources.lock();
    let mut entry = sources.at(Place::default());
    while let Some((place, source)) = entry {
        let next = sources.at(place.past());
        if !visit(sources, source) {
            break;
        }
        entry = next.and_then(|(next, _)| sources.at(next));
    }
    sources.unlock();
}

/// Visit every source that still has a reference.
pub fn each_alive<S: Sources>(sources: &mut S, mut visit: impl FnMut(&mut S, S::Source)) {
    let mut held = Vec::new();
    sources.lock();
    let mut entry = sources.at(Place::default());
    while let Some((place, source)) = entry {
        if let Some(strong) = sources.strong(source) {
            held.push(strong);
            visit(sources, source);
        }
        entry = sources.at(place.past());
    }
    sources.unlock();
    drop(held);
}
