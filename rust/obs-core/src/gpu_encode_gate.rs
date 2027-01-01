//! Safe core of `libobs/obs-video-gpu-encode-gate.c.h` (#7707): the
//! teardown gate of a mix's GPU encoders.
//!
//! RED stub: keeps no lock, no flag and no count, and never waits.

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

/// The teardown gate of one mix's GPU encoders.
#[derive(Default)]
pub struct TeardownGate;

impl TeardownGate {
    /// Not locked, not tearing down, no waiter.
    #[must_use]
    pub fn new() -> Self {
        Self
    }

    /// Takes the gate's lock.
    pub fn lock(&self) {}

    /// Lets the gate's lock go.
    pub fn unlock(&self) {}

    /// Waits for the next wake.
    pub fn wait(&self) -> bool {
        false
    }

    /// Wakes every wait.
    pub fn wake(&self) -> bool {
        false
    }

    /// Whether a stop tears the pool down.
    #[must_use]
    pub fn tearing_down(&self) -> bool {
        false
    }

    /// Marks, or clears, the teardown.
    pub fn set_tearing_down(&self, _tearing_down: bool) {}

    /// One more stop waits for the pool to go inactive.
    pub fn add_waiter(&self) {}

    /// One stop's wait is over; true when no stop waits any more.
    pub fn remove_waiter(&self) -> bool {
        false
    }

    /// Whether a stop still waits for the pool to go inactive.
    #[must_use]
    pub fn has_waiters(&self) -> bool {
        false
    }

    /// The count of stops that still wait.
    #[must_use]
    pub fn waiters(&self) -> i64 {
        0
    }

    /// Whether a caller holds the lock.
    #[must_use]
    pub fn is_locked(&self) -> bool {
        false
    }
}
