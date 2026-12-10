//! Safe core of `libobs/obs-audio-monitoring-dedup.c.h`:
//! `apply_monitoring_deduplication()` and
//! `set_monitoring_duplication_source()` (#6459).
//!
//! - [`apply`]: the core `deduplication_changed` signal's handler. It hands
//!   the signal's source (none when the calldata has no `source`) to the
//!   audio thread, never waiting, and ignores its private data.
//! - [`store`]: the task it queues. It stores the source, none included, as
//!   the one the audio render skips while a capture-device output
//!   duplicates the monitor. No reference is taken.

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

/// What the two functions do to libobs.
pub trait Dedup {
    /// A source, or none.
    type Source: Copy;
    /// `obs_queue_task(OBS_TASK_AUDIO, set_monitoring_duplication_source,
    /// source, false)`.
    fn queue_store(&mut self, source: Self::Source);
    /// `obs->audio.monitoring_duplicating_source = source`.
    fn store(&mut self, source: Self::Source);
}

/// `apply_monitoring_deduplication()`: queue [`store`] of the signal's
/// source on the audio thread.
pub fn apply<D: Dedup>(_dedup: &mut D, _source: D::Source) {
    // RED stub (#6459): nothing queued yet.
}

/// `set_monitoring_duplication_source()`: store the source.
pub fn store<D: Dedup>(_dedup: &mut D, _source: D::Source) {
    // RED stub (#6459): nothing stored yet.
}
