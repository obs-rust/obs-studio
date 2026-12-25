//! The walks over the core's sources that run a callback (#7702).
//!
//! Both hold the sources' mutex for the whole walk and go in creation order.
//! The mutex is recursive, so a callback can create, remove, rename and release
//! sources. The walk keeps a [`Place`] and no link of a source: whatever the
//! callback takes out, the next step starts from the registry.
//!
//! - [`each`] is uthash's `HASH_ITER`, as `obs_enum_all_sources()` has it: the
//!   next source is chosen before the callback, so a source created during the
//!   callback of the last one is not visited. It takes no reference and visits
//!   a source that has none left: the C API shows both, and an existing C test
//!   checks them.
//! - [`each_alive`] is the walk of `obs_save_sources_filtered()`: the next
//!   source is chosen after the callback. It holds a reference to each source
//!   it visits, passes over one that has none left, and gives the references
//!   back after the unlock. One of them can be the last: that destroys the
//!   source, which must not run with the mutex held.

#![deny(
    clippy::arithmetic_side_effects,
    clippy::as_conversions,
    clippy::indexing_slicing,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unimplemented,
    clippy::unreachable
)]

use crate::context_registry::Place;

/// The core's sources, as a walk sees them.
pub trait Sources {
    /// A listed source, by identity.
    type Source: Copy;
    /// A strong reference, given back when dropped.
    type Strong;
    fn lock(&mut self);
    fn unlock(&mut self);
    /// The oldest source at `place` or after it.
    fn at(&mut self, place: Place) -> Option<(Place, Self::Source)>;
    /// A reference to a listed source; `None` when it has none left.
    fn strong(&mut self, source: Self::Source) -> Option<Self::Strong>;
}

/// Visit every source until `visit` answers false.
pub fn each<S: Sources>(_sources: &mut S, _visit: impl FnMut(S::Source) -> bool) {
    todo!("#7702")
}

/// Visit every source that still has a reference.
pub fn each_alive<S: Sources>(_sources: &mut S, _visit: impl FnMut(S::Source)) {
    todo!("#7702")
}
