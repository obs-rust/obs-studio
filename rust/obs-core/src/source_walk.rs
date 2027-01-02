//! The walks over the core's sources that run a callback (#7702).
//!
//! [`each`] and [`each_alive`] hold the sources' mutex for the whole walk and go
//! in creation order. The mutex is recursive, so a callback can create, remove, rename and release
//! sources. The walk keeps a [`Place`] and no link of a source: whatever the
//! callback takes out, the next step starts from the registry.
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
//! [`next_alive`] is one step of a walk that runs its callback without the mutex
//! (#8020): the next source with a reference, and its place. The caller holds
//! that reference during its callback and gives it back without the mutex.
//! Meanwhile other threads may add, rename and remove sources. One that is gone
//! before its turn is passed over; a new one is the newest, so it is visited.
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

/// The oldest source at `from` or after it that still has a reference, with its
/// place and a new reference. The mutex is held only for this step.
pub fn next_alive<S: Sources>(
    sources: &mut S,
    from: Place,
) -> Option<(Place, S::Source, S::Strong)> {
    sources.lock();
    let mut entry = sources.at(from);
    let mut found = None;
    while let Some((place, source)) = entry {
        if let Some(strong) = sources.strong(source) {
            found = Some((place, source, strong));
            break;
        }
        entry = sources.at(place.past());
    }
    sources.unlock();
    found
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
