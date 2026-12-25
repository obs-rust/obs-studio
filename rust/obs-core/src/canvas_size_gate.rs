//! How a canvas's base size is read without owning the canvas (#7763).
//!
//! The C took a strong reference for each read. When another thread released
//! the others meanwhile, the read's release was the last one and destroyed the
//! canvas on the reading thread, which holds a scene's locks, or the mix list's
//! during a render: a deadlock, or a walk over a half-edited scene (#7925).
//!
//! Here a reader takes no reference. It enters the gate, checks that the
//! canvas still has an owner, and copies the size. The canvas's destroy passes
//! the gate once after the last reference is gone and before it frees
//! anything: a reader that saw an owner has left by then, and a later one sees
//! none.
//!
//! Nothing is locked, called back or waited for inside the gate, so waiting for
//! it cannot deadlock, whatever the waiting thread holds. A waiting destroy
//! goes before new readers (`std`'s lock does not starve a writer), so frequent
//! reads do not hold it up.
use obs_util::ffi::tsan;
use std::sync::{PoisonError, RwLock, RwLockReadGuard};

/// The gate between size reads and canvas destroys.
pub struct SizeGate(RwLock<()>);

/// The one gate of all canvases.
pub static CANVAS_SIZES: SizeGate = SizeGate::new();

/// A reader inside the gate. Take no lock and call nothing that could while it
/// is alive.
pub struct Reading<'a> {
    gate: &'a SizeGate,
    _lock: RwLockReadGuard<'a, ()>,
}

impl SizeGate {
    pub const fn new() -> Self {
        Self(RwLock::new(()))
    }

    /// Enter to read. A canvas that has an owner afterwards stays allocated
    /// until the result is dropped.
    pub fn read(&self) -> Reading<'_> {
        Reading {
            gate: self,
            _lock: self.0.read().unwrap_or_else(PoisonError::into_inner),
        }
    }

    /// Wait until every reader that may have seen the canvas with an owner has
    /// left. The canvas's last reference must be gone.
    pub fn wait_for_readers(&self) {
        drop(self.0.write().unwrap_or_else(PoisonError::into_inner));
        tsan::acquire(self);
    }
}

impl Default for SizeGate {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for Reading<'_> {
    fn drop(&mut self) {
        // TSan does not see std's lock (#3507). This runs before the lock is
        // given back.
        tsan::release(self.gate);
    }
}
