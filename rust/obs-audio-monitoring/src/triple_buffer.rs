//! Wait-free single-writer / single-reader triple buffer (`#6353`).
//!
//! Enables lock-free, allocation-free snapshot handoff (such as channel routing
//! tables and monitoring source lists) from control threads to real-time audio
//! callbacks in O(1) using a single atomic byte exchange.

use core::cell::UnsafeCell;
use core::sync::atomic::{AtomicU8, Ordering};

const SLOT_MASK: u8 = 0x03;
const DIRTY_BIT: u8 = 0x04;

/// Aligns an atomic index to its own 64-byte cache line.
#[repr(align(64))]
struct CachePadded<T>(T);

/// Wait-free single-writer / single-reader triple buffer.
///
/// Invariant: `{write_idx, middle_state & SLOT_MASK, read_idx}` is always a
/// permutation of `{0, 1, 2}`. The writer only mutates `slots[write_idx]` before
/// swapping with `middle_state` (`AcqRel`), and the reader only reads
/// `slots[read_idx]` after swapping with `middle_state` (`AcqRel`).
pub struct TripleBuffer<T> {
    slots: [UnsafeCell<T>; 3],
    middle_state: CachePadded<AtomicU8>,
    write_idx: CachePadded<AtomicU8>,
    read_idx: CachePadded<AtomicU8>,
}

// SAFETY: Disjoint slot ownership between the single publisher and single
// consumer is enforced by the atomic permutation swap on `middle_state`.
unsafe impl<T: Send> Send for TripleBuffer<T> {}
// SAFETY: see `Send`.
unsafe impl<T: Send> Sync for TripleBuffer<T> {}

impl<T: Clone> TripleBuffer<T> {
    /// Creates a new triple buffer initialized with `initial` in all three slots.
    #[must_use]
    pub fn new(initial: T) -> Self {
        Self {
            slots: [
                UnsafeCell::new(initial.clone()),
                UnsafeCell::new(initial.clone()),
                UnsafeCell::new(initial),
            ],
            middle_state: CachePadded(AtomicU8::new(0)),
            write_idx: CachePadded(AtomicU8::new(1)),
            read_idx: CachePadded(AtomicU8::new(2)),
        }
    }

    /// Publishes a new snapshot from the single writer thread (wait-free, O(1)).
    pub fn publish(&self, value: T) {
        let w = self.write_idx.0.load(Ordering::Relaxed) as usize;
        // SAFETY: `w` is exclusively owned by the single writer until the swap below.
        unsafe {
            *self.slots[w].get() = value;
        }
        let prev = self
            .middle_state
            .0
            .swap((w as u8) | DIRTY_BIT, Ordering::AcqRel);
        self.write_idx.0.store(prev & SLOT_MASK, Ordering::Relaxed);
    }

    /// Reads the latest published snapshot from the single reader thread
    /// (wait-free, O(1), zero locks).
    #[must_use]
    pub fn read(&self) -> T {
        if (self.middle_state.0.load(Ordering::Relaxed) & DIRTY_BIT) != 0 {
            let r = self.read_idx.0.load(Ordering::Relaxed);
            let prev = self.middle_state.0.swap(r, Ordering::AcqRel);
            self.read_idx.0.store(prev & SLOT_MASK, Ordering::Relaxed);
        }
        let r = self.read_idx.0.load(Ordering::Relaxed) as usize;
        // SAFETY: `r` is exclusively owned by the single reader; the writer cannot
        // observe `r` until the reader swaps it back into `middle_state`.
        unsafe { (*self.slots[r].get()).clone() }
    }

    /// Returns true if a newer snapshot is waiting to be picked up by [`Self::read`].
    #[must_use]
    pub fn has_update(&self) -> bool {
        (self.middle_state.0.load(Ordering::Acquire) & DIRTY_BIT) != 0
    }
}
