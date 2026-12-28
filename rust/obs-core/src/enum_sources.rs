//! Safe core of `libobs/obs-enum-sources.c.h`: the walks of
//! `obs_enum_sources()`, `obs_enum_all_sources()`, `obs_enum_canvases()` and
//! `obs_canvas_enum_scenes()` (#5495).
//!
//! - [`enum_sources`]: every source with a reference left, in creation order,
//!   one step of [`crate::source_walk::next_alive`] at a time; skips a private
//!   source; calls back for an input, then (unless that call answered false)
//!   for a source whose id is the group's; a false answer ends the walk. The
//!   source table's mutex is held to find the next source only, not for the
//!   callback or a release (#8020). The next source is found before the
//!   reference to the last one goes, as the C has to do it.
//! - `obs_enum_all_sources()` is [`crate::source_walk::each`].
//! - [`enum_canvases`]: every named canvas, no reference taken; each entry's
//!   next link is read before its callback (uthash's `HASH_ITER`), so the
//!   callback may unlink the current entry. A false answer stops it. The head
//!   is read before the canvases' mutex is taken, as the original does.
//! - [`canvas_enum_scenes`]: under the canvas's own sources mutex, the
//!   canvas's sources in name-table order, each referenced for the call and
//!   released after; only a listed entry of scene type is called back; a
//!   false answer releases and stops.
//!
//! The tables, their links, the mutexes, the reference counting and the
//! source fields stay in C, behind the traits below; this module decides
//! which reads and calls are made, and in which order.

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
use crate::source_walk::{self, next_alive};

/// One hash table walk as the original sees it: its mutex, its head, each
/// entry's next link and the caller's callback.
pub trait Table {
    /// A listed entry, passed by identity.
    type Entry: Copy;
    /// Locks the table's mutex (re-entrant for this thread).
    fn lock(&mut self);
    /// Unlocks it once.
    fn unlock(&mut self);
    /// One read of the table's head.
    fn first(&mut self) -> Option<Self::Entry>;
    /// One read of `entry`'s next link.
    fn next(&mut self, entry: Self::Entry) -> Option<Self::Entry>;
    /// The caller's callback with its `param` and the entry; `false` stops
    /// the walk.
    fn visit(&mut self, entry: Self::Entry) -> bool;
}

/// A table whose entries are sources, referenced for the callback.
pub trait Referenced: Table {
    /// `obs_source_get_ref(entry)`: the new reference, or `None` for a
    /// source with no reference left.
    fn get_ref(&mut self, entry: Self::Entry) -> Option<Self::Entry>;
    /// `obs_source_release(entry)`.
    fn release(&mut self, entry: Self::Entry);
}

/// The core's sources as [`enum_sources`] reads them, each with a reference
/// held.
pub trait Sources: source_walk::Sources {
    /// `source->context.private`.
    fn private(&mut self, source: Self::Source) -> bool;
    /// `source->info.type == OBS_SOURCE_TYPE_INPUT`.
    fn input(&mut self, source: Self::Source) -> bool;
    /// `strcmp(source->info.id, group_info.id) == 0`.
    fn group(&mut self, source: Self::Source) -> bool;
    /// The caller's callback, without the mutex; `false` stops the walk.
    fn call(&mut self, source: Self::Source) -> bool;
    /// `obs_source_release()` of the walk's reference, without the mutex.
    fn give_back(&mut self, strong: Self::Strong) {
        drop(strong);
    }
}

/// A canvas's sources as [`canvas_enum_scenes`] reads them.
pub trait Scenes: Referenced {
    /// `source->info.type == OBS_SOURCE_TYPE_SCENE`.
    fn scene(&mut self, source: Self::Entry) -> bool;
}

/// `obs_enum_sources()` over `sources`.
pub fn enum_sources<S: Sources>(sources: &mut S) {
    let mut current = next_alive(sources, Place::default());
    while let Some((place, source, strong)) = current {
        // An input whose call answered true is asked for the group id too, as
        // in the original's `if (input && !call) ... else if (group && !call)`.
        let stop = !sources.private(source)
            && ((sources.input(source) && !sources.call(source))
                || (sources.group(source) && !sources.call(source)));
        current = if stop {
            None
        } else {
            next_alive(sources, place.past())
        };
        sources.give_back(strong);
    }
}

/// uthash's `HASH_ITER` from `head`: each entry's next link is read before
/// its callback.
fn iterate<T: Table>(table: &mut T, head: Option<T::Entry>) {
    let mut entry = head;
    while let Some(current) = entry {
        entry = table.next(current);
        if !table.visit(current) {
            break;
        }
    }
}

/// `obs_enum_canvases()` over the named canvases. The head is read before
/// the canvases' mutex is taken, as the original reads it.
pub fn enum_canvases<T: Table>(canvases: &mut T) {
    let head = canvases.first();
    canvases.lock();
    iterate(canvases, head);
    canvases.unlock();
}

/// `obs_canvas_enum_scenes()` over one canvas's sources. The scene type is
/// asked of the listed entry, as the original does.
pub fn canvas_enum_scenes<S: Scenes>(scenes: &mut S) {
    scenes.lock();
    let mut source = scenes.first();
    while let Some(listed) = source {
        if let Some(s) = scenes.get_ref(listed) {
            if scenes.scene(listed) && !scenes.visit(s) {
                scenes.release(s);
                break;
            }
            scenes.release(s);
        }
        source = scenes.next(listed);
    }
    scenes.unlock();
}
