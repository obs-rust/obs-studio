//! Stored canvas flags and removal status without filtering.
//!
//! `obs_canvas_remove()` sets the removed bit while other threads read the
//! flags, so every access after the canvas is created goes through here and
//! is atomic (#7747).

use core::sync::atomic::{AtomicU32, Ordering::SeqCst};

/// Return every stored bit, including private and unknown bits.
pub fn stored_flags(flags: &AtomicU32) -> u32 {
    flags.load(SeqCst)
}

/// Whether the stored flags mark the canvas as removed.
pub fn stored_removed(flags: &AtomicU32) -> bool {
    crate::canvas_rules::removed(stored_flags(flags))
}

/// Replace every stored bit.
pub fn store_flags(flags: &AtomicU32, value: u32) {
    flags.store(value, SeqCst);
}
