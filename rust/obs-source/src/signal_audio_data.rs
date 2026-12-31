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
//! Intentional difference from C (#7708): a callback can add and remove
//! callbacks of the source it is called for. In the C it waits for the mutex
//! that its own thread holds, for ever. Here the [`Position`] of the walk
//! follows each entry that leaves the list ([`Position::erased`]): an entry
//! removed before its turn is not called, every other one is called once, and
//! one added during the walk is first called by the next walk.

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

use core::cell::Cell;

/// The audio capture list of one live source, locked. Dropping it unlocks.
pub trait Locked {
    /// `audio_cb_list.num`.
    fn count(&self) -> usize;
    /// Reads `audio_cb_list.array[index]` as the list is now and calls it
    /// with the source, the packet and the muted flag.
    fn call(&mut self, index: usize);
}

/// Where a walk is: the entries below it are still to be called.
#[derive(Debug, Default)]
pub struct Position(Cell<usize>);

impl Position {
    /// A walk that has not started: no entry is to be called.
    #[must_use]
    pub const fn new() -> Self {
        Self(Cell::new(0))
    }
    /// Takes the next entry, from the last to the first.
    fn step(&self) -> Option<usize> {
        let index = self.0.get().checked_sub(1)?;
        self.0.set(index);
        Some(index)
    }
    /// The entry at `index` left the list, and the ones after it moved down.
    pub fn erased(&self, index: usize) {
        let left = self.0.get();
        if index < left {
            self.0.set(left.saturating_sub(1));
        }
    }
}

/// One source's capture list, and one walk over it.
pub trait Source {
    /// The locked capture list.
    type Locked<'a>: Locked
    where
        Self: 'a;
    /// Takes `audio_cb_mutex`.
    fn lock(&self) -> Self::Locked<'_>;
    /// The position of this walk. Whoever erases an entry while the walk holds
    /// the mutex calls [`Position::erased`] on it.
    fn position(&self) -> &Position;
}

/// `source_signal_audio_data(source, in, muted)`; the packet and the flag
/// are the [`Locked::call`] implementation's.
pub fn signal<S: Source>(source: &S) {
    let mut list = source.lock();
    let position = source.position();
    position.0.set(list.count());
    while let Some(index) = position.step() {
        list.call(index);
    }
}
