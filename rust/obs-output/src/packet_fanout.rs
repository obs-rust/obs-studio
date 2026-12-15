//! Shared refcounted encoder packet fan-out across simultaneous outputs (#6573).
//!
//! Tracks the per-thread fan-out scope while `send_off_encoder_packet()`
//! dispatches one encoded packet to multiple outputs (`callbacks.num > 1`),
//! so sibling consumers (`interleave_packets`, `process_delay`) share one
//! refcounted payload allocation instead of allocating and copying the full
//! bitstream N times.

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

/// One thread-local fan-out slot for a single `send_off_encoder_packet()` call.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FanoutSlot<P> {
    raw_id: usize,
    raw_size: usize,
    shared: Option<P>,
}

impl<P: Copy> FanoutSlot<P> {
    /// An inactive slot (no shared fan-out in progress).
    #[must_use]
    pub const fn empty() -> Self {
        Self {
            raw_id: 0,
            raw_size: 0,
            shared: None,
        }
    }

    /// Starts a fan-out slot for `(raw_id, raw_size)` when `callback_count > 1`
    /// and `raw_id != 0`.
    #[must_use]
    pub const fn begin(_raw_id: usize, _raw_size: usize, _callback_count: usize) -> Self {
        // RED stub: baseline does not share payloads across outputs yet.
        Self::empty()
    }

    /// Whether this slot is active.
    #[must_use]
    pub const fn is_active(&self) -> bool {
        self.raw_id != 0
    }

    /// Whether `(src_id, src_size)` matches the active fan-out packet.
    #[must_use]
    pub const fn matches(&self, src_id: usize, src_size: usize) -> bool {
        self.raw_id != 0 && self.raw_id == src_id && self.raw_size == src_size
    }

    /// Acquires an owned payload handle for `(src_id, src_size)`.
    pub fn acquire<Create, Share>(
        &mut self,
        _src_id: usize,
        _src_size: usize,
        create: Create,
        _share: Share,
    ) -> P
    where
        Create: FnOnce() -> P,
        Share: FnOnce(P) -> P,
    {
        // RED stub: baseline allocates a fresh copy for every output.
        create()
    }

    /// Ends the slot and returns the scope's retained shared handle, if any.
    pub fn finish(&mut self) -> Option<P> {
        self.raw_id = 0;
        self.raw_size = 0;
        self.shared.take()
    }
}
