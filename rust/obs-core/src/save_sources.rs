//! Safe core of `libobs/obs-save-sources.c.h`: the walk and selection of
//! `obs_save_sources_filtered()` and `obs_save_sources()` (#5567), the
//! scene-collection save every frontend uses.
//!
//! A new array first, outside the lock. Then [`each_alive`] walks the core's
//! sources in creation order under the sources mutex. For each source the C's
//! checks run in the C's order, each one only when the ones before it passed:
//! not a filter, not removed, not temp-removed (hidden), not private, and then
//! the caller's callback. A source the callback keeps is saved, its save pushed
//! into the array and then released. After the walk the array is returned; the
//! caller owns it.
//!
//! Intentional difference (#7702): the walk holds a reference to each source it
//! visits and skips one that has none left. The C held none, so a callback that
//! dropped the last reference left it saving a freed source, and it saved a
//! source that was being destroyed.
//!
//! The source fields and the data calls stay in C, behind [`Save`]; this module
//! decides which reads and calls are made, and in which order.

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

use crate::source_walk::{Sources, each_alive};

/// The core's sources and the data calls, as the original sees them.
pub trait Save: Sources {
    /// A saved source's data, passed by identity.
    type Data: Copy;
    /// The array the save returns, passed by identity.
    type Array: Copy;
    /// `obs_data_array_create()`.
    fn array_create(&mut self) -> Self::Array;
    /// One read of whether `source`'s type is `OBS_SOURCE_TYPE_FILTER`.
    fn is_filter(&mut self, source: Self::Source) -> bool;
    /// One read of `source->removed`.
    fn removed(&mut self, source: Self::Source) -> bool;
    /// One read of `source->temp_removed`.
    fn temp_removed(&mut self, source: Self::Source) -> bool;
    /// One read of `source->context.private`.
    fn private(&mut self, source: Self::Source) -> bool;
    /// `obs_save_source(source)`.
    fn save(&mut self, source: Self::Source) -> Self::Data;
    /// `obs_data_array_push_back(array, data)`.
    fn push(&mut self, array: Self::Array, data: Self::Data);
    /// `obs_data_release(data)`.
    fn release(&mut self, data: Self::Data);
}

/// `obs_save_sources_filtered(cb, param)` over `sources`, with `keep` the
/// caller's callback bound to its parameter.
pub fn save_sources_filtered<S: Save>(
    sources: &mut S,
    mut keep: impl FnMut(S::Source) -> bool,
) -> S::Array {
    let array = sources.array_create();
    each_alive(sources, |sources, source| {
        // The C's `&&` chain: each check only when the ones before it passed.
        if !sources.is_filter(source)
            && !sources.removed(source)
            && !sources.temp_removed(source)
            && !sources.private(source)
            && keep(source)
        {
            let data = sources.save(source);
            sources.push(array, data);
            sources.release(data);
        }
    });
    array
}

/// `obs_save_sources()` over `sources`: every candidate kept.
pub fn save_sources<S: Save>(sources: &mut S) -> S::Array {
    save_sources_filtered(sources, |_| true)
}
