//! Safe core of `libobs/obs-reset-source-uuids.c.h`: the walk of
//! `obs_reset_source_uuids()` (#5520).
//!
//! Under the sources mutex, held across the whole walk, each source in creation
//! order gets a new UUID: the old one is retired, a new one generated, and the
//! registry finds the source by the new one. Its place stays. The C moved every
//! entry to a new hash table in the same order. No validation, reference
//! counting or signal.
//!
//! Intentional difference (#8020): the C frees the old UUID at once. Here it
//! stays valid until the source is freed, as a replaced name does, because a
//! thread without the mutex may still read it.
//!
//! The mutex, the allocator and the UUID generator stay in C, behind
//! [`Uuids`].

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

use crate::source_walk::{Listed, each};

/// The core's sources and their UUIDs.
pub trait Uuids: Listed {
    /// Keep `source->context.uuid` until the source is freed.
    fn retire_uuid(&mut self, source: Self::Source);
    /// `source->context.uuid = os_generate_uuid()`.
    fn new_uuid(&mut self, source: Self::Source);
    /// Find the source by its UUID as it is now.
    fn list_uuid(&mut self, source: Self::Source);
}

/// `obs_reset_source_uuids()` over `sources`.
pub fn reset_source_uuids<S: Uuids>(sources: &mut S) {
    each(sources, |sources, source| {
        sources.retire_uuid(source);
        sources.new_uuid(source);
        sources.list_uuid(source);
        true
    });
}
