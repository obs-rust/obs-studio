//! The core's list of audio sources: how a source goes on it when it is
//! created (`obs_source_init_finalize()`) and leaves it when it is destroyed
//! (`obs_source_destroy()`), which the audio tick walks (#7708).
//!
//! The list is linked through the sources. Each one has the next source and
//! the *slot* that names it: the head of the list, or the `next_audio_source`
//! of the source before it. A source that is not on the list has no slot.
//!
//! No intentional differences from C.

#![deny(
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing,
    clippy::as_conversions,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unimplemented,
    clippy::unreachable
)]

/// The links of the list, whose mutex the caller holds.
pub trait Links {
    /// A live source.
    type Source: Copy;
    /// A place that names a source.
    type Slot: Copy;
    /// `&obs->data.first_audio_source`.
    fn head(&self) -> Self::Slot;
    /// `&source->next_audio_source`.
    fn next_slot(&self, source: Self::Source) -> Self::Slot;
    /// `*slot`.
    fn read(&self, slot: Self::Slot) -> Option<Self::Source>;
    /// `*slot = source`.
    fn write(&mut self, slot: Self::Slot, source: Option<Self::Source>);
    /// `source->prev_next_audio_source`.
    fn slot_of(&self, source: Self::Source) -> Option<Self::Slot>;
    /// `source->prev_next_audio_source = slot`.
    fn set_slot_of(&mut self, source: Self::Source, slot: Self::Slot);
}

/// Puts a source that is on no list at the front. Stub: links nothing yet.
pub fn link_front<L: Links>(_links: &mut L, _source: L::Source) {}

/// Takes a source off the list; nothing for one that is not on it. Stub: takes
/// nothing off yet.
pub fn unlink<L: Links>(_links: &mut L, _source: L::Source) {}
