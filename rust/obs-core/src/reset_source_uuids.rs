//! Safe core of `libobs/obs-reset-source-uuids.c.h`: the walk of
//! `obs_reset_source_uuids()` (#5520).
//!
//! Under the sources mutex, held across the whole walk, each source in creation
//! order gets a new UUID: the old one is kept until the source is freed
//! (another thread may still read it, #8020), a new one generated, and the
//! registry finds the source by the new one. Its place stays. The C moved every
//! entry to a new hash table in the same order. No validation, reference
//! counting or signal.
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
    /// `obs_context_keep_uuid(&source->context)`.
    fn keep_uuid(&mut self, source: Self::Source);
    /// `source->context.uuid = os_generate_uuid()`.
    fn new_uuid(&mut self, source: Self::Source);
    /// Find the source by its UUID as it is now.
    fn list_uuid(&mut self, source: Self::Source);
}

/// `obs_reset_source_uuids()` over `sources`.
pub fn reset_source_uuids<S: Uuids>(sources: &mut S) {
    each(sources, |sources, source| {
        sources.keep_uuid(source);
        sources.new_uuid(source);
        sources.list_uuid(source);
        true
    });
}
