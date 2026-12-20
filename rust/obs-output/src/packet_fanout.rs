//! Shared refcounted encoder packet fan-out across simultaneous outputs (#6573).
//!
//! Tracks the per-thread fan-out scope while `send_off_encoder_packet()`
//! dispatches one encoded packet to multiple outputs (`callbacks.num > 1`),
//! so sibling consumers (`interleave_packets`, `process_delay`) share one
//! refcounted payload allocation instead of allocating and copying the full
//! bitstream N times.
//!
//! Invariants:
//! - Inactive when `callback_count <= 1` or `raw_id == 0` (single-output
//!   encoders and NULL payloads pay zero allocation or sharing overhead).
//! - Lazy creation: the shared refcounted payload is allocated only when the
//!   first matching consumer actually requests an owned packet, so frames
//!   dropped by every callback (e.g. inactive outputs or callbacks waiting for
//!   their first keyframe) allocate nothing.
//! - Exact match on `(raw_id, raw_size)`: any callback receiving a distinct
//!   buffer (such as `send_first_video_packet()`'s temporary SEI-prepended
//!   copy) bypasses sharing and allocates its own independent refcounted copy.
//! - Re-entrant scopes save and restore the enclosing slot; leaving a scope
//!   returns the scope's own retained reference so the caller releases it
//!   after unlocking `callbacks_mutex`.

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
    /// and `raw_id != 0`; otherwise returns an inactive slot.
    #[must_use]
    pub const fn begin(raw_id: usize, raw_size: usize, callback_count: usize) -> Self {
        if callback_count > 1 && raw_id != 0 {
            Self {
                raw_id,
                raw_size,
                shared: None,
            }
        } else {
            Self::empty()
        }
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
    ///
    /// Matching consumers lazily invoke `create` once to build the shared
    /// refcounted block (whose initial reference belongs to this slot) and
    /// invoke `share` to acquire each consumer's reference. Non-matching
    /// packets bypass sharing and call `create` directly.
    pub fn acquire<Create, Share>(
        &mut self,
        src_id: usize,
        src_size: usize,
        create: Create,
        share: Share,
    ) -> P
    where
        Create: FnOnce() -> P,
        Share: FnOnce(P) -> P,
    {
        if !self.matches(src_id, src_size) {
            return create();
        }
        let shared = match self.shared {
            Some(existing) => existing,
            None => {
                let created = create();
                self.shared = Some(created);
                created
            }
        };
        share(shared)
    }

    /// Ends the slot and returns the scope's retained shared handle, if any.
    pub fn finish(&mut self) -> Option<P> {
        self.raw_id = 0;
        self.raw_size = 0;
        self.shared.take()
    }
}
