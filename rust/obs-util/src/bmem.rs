//! Safe core of `libobs/util/bmem.c`: the alignment arithmetic and the
//! allocation counter.
//!
//! The C ABI shims (`bmalloc`, `brealloc`, `bfree`, ...) live in
//! [`crate::ffi::bmem`] and use these pure functions.

use core::sync::atomic::{AtomicUsize, Ordering, fence};

/// `ALIGNMENT` in `bmem.c`: every block returned by `bmalloc` is aligned to
/// this many bytes.
pub const ALIGNMENT: usize = 32;

pub use crate::platform::{CLong, CLongAtomic};

/// Number of cache-line-aligned counter stripes used to eliminate cross-core
/// cache-line bouncing on `bmalloc`/`bfree`.
const STRIPE_COUNT: usize = 64;

static NEXT_STRIPE: AtomicUsize = AtomicUsize::new(0);

thread_local! {
    static THREAD_STRIPE: usize =
        NEXT_STRIPE.fetch_add(1, Ordering::Relaxed) & (STRIPE_COUNT - 1);
}

#[inline]
fn thread_stripe() -> usize {
    THREAD_STRIPE.with(|&idx| idx)
}

#[repr(align(64))]
#[derive(Debug)]
struct Stripe(CLongAtomic);

/// Offset added to a raw `malloc` address by the `ALIGNMENT_HACK`:
/// `((~addr) & (ALIGNMENT - 1)) + 1`. Always in `1..=ALIGNMENT`, so it fits
/// in the single byte stored just before the returned pointer. An address that
/// is already aligned gets the full `ALIGNMENT`.
pub const fn aligned_offset(addr: usize) -> usize {
    ((!addr) & (ALIGNMENT - 1)) + 1
}

/// The address handed back to the caller for a raw allocation at `addr`.
pub const fn aligned_addr(addr: usize) -> usize {
    addr.wrapping_add(aligned_offset(addr))
}

/// The raw allocation address recovered from the user address `addr` and the
/// offset byte stored before it.
pub const fn raw_addr(addr: usize, stored_offset: u8) -> usize {
    addr.wrapping_sub(stored_offset as usize)
}

/// The `num_allocs` counter, striped across 64 cache-line-aligned atomics so
/// concurrent `bmalloc`/`bfree` calls across video, audio, encode, and UI
/// threads do not bounce a single cache line.
#[derive(Debug)]
pub struct AllocCounter {
    stripes: [Stripe; STRIPE_COUNT],
}

impl AllocCounter {
    pub const fn new() -> Self {
        Self {
            stripes: [const { Stripe(CLongAtomic::new(0)) }; STRIPE_COUNT],
        }
    }

    /// `os_atomic_inc_long`.
    #[inline]
    pub fn inc(&self) {
        self.stripes[thread_stripe()]
            .0
            .fetch_add(1, Ordering::Relaxed);
    }

    /// `os_atomic_dec_long`.
    #[inline]
    pub fn dec(&self) {
        self.stripes[thread_stripe()]
            .0
            .fetch_sub(1, Ordering::Relaxed);
    }

    pub fn get(&self) -> CLong {
        fence(Ordering::SeqCst);
        let mut total: CLong = 0;
        for stripe in &self.stripes {
            total = total.wrapping_add(stripe.0.load(Ordering::Relaxed));
        }
        total
    }
}

impl Default for AllocCounter {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::thread;

    #[test]
    fn alloc_counter_is_cache_line_striped() {
        assert!(
            core::mem::align_of::<AllocCounter>() >= 64,
            "AllocCounter should be cache-line aligned to avoid false sharing"
        );
        assert!(
            core::mem::size_of::<AllocCounter>() >= 64 * 64,
            "AllocCounter should span 64 cache-line-aligned stripes to eliminate cross-thread contention"
        );
    }

    #[test]
    fn alloc_counter_cross_thread_exact() {
        let counter = Arc::new(AllocCounter::new());
        let mut handles = Vec::new();
        for _ in 0..8 {
            let c = Arc::clone(&counter);
            handles.push(thread::spawn(move || {
                for _ in 0..1000 {
                    c.inc();
                }
            }));
        }
        for h in handles {
            h.join().unwrap();
        }
        assert_eq!(counter.get(), 8000);
        let mut dec_handles = Vec::new();
        for _ in 0..8 {
            let c = Arc::clone(&counter);
            dec_handles.push(thread::spawn(move || {
                for _ in 0..1000 {
                    c.dec();
                }
            }));
        }
        for h in dec_handles {
            h.join().unwrap();
        }
        assert_eq!(counter.get(), 0);
    }
}
