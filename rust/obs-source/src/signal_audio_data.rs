//! Safe core of `libobs/obs-source-signal-audio-data.c.h`:
//! `source_signal_audio_data()`, the last step of a source's audio output
//! path, which hands each packet to the source's audio capture callbacks.
//!
//! The source's capture list is locked, its count read once, and every
//! entry from the last to the first is read from the list as it is at that
//! moment and called with the packet and the muted flag, under the mutex,
//! which is released after the last call (when the [`Locked`] guard drops).
//! Nothing is checked first: both callers pass a live source and packet.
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

/// The audio capture list of one live source, locked. Dropping it unlocks.
pub trait Locked {
    /// `audio_cb_list.num`.
    fn count(&self) -> usize;
    /// Reads `audio_cb_list.array[index]` as the list is now and calls it
    /// with the source, the packet and the muted flag.
    fn call(&mut self, index: usize);
}

/// One source's capture list.
pub trait Source {
    /// The locked capture list.
    type Locked<'a>: Locked
    where
        Self: 'a;
    /// Takes `audio_cb_mutex`.
    fn lock(&self) -> Self::Locked<'_>;
}

/// `source_signal_audio_data(source, in, muted)`; the packet and the flag
/// are the [`Locked::call`] implementation's.
pub fn signal<S: Source>(source: &S) {
    let mut list = source.lock();
    for index in (0..list.count()).rev() {
        list.call(index);
    }
}
