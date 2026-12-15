//! A counting global allocator for `obs-media-io` allocation tests.
//!
//! One test executable can have only one `#[global_allocator]`, and
//! `obs-media-io` compiles its unit tests and `tests/suite.rs` into one
//! binary. Counts are thread-local so parallel tests do not disturb each
//! other, and every allocation forwards straight to [`System`].

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

struct Counting;

thread_local! {
    static ALLOCS: Cell<usize> = const { Cell::new(0) };
    static ALLOC_BYTES: Cell<usize> = const { Cell::new(0) };
}

// SAFETY: forwards every call to the system allocator unchanged.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let _ = ALLOCS.try_with(|n| n.set(n.get() + 1));
        let _ = ALLOC_BYTES.try_with(|b| b.set(b.get() + layout.size()));
        // SAFETY: same contract as the caller's.
        unsafe { System.alloc(layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        let _ = ALLOCS.try_with(|n| n.set(n.get() + 1));
        let _ = ALLOC_BYTES.try_with(|b| b.set(b.get() + layout.size()));
        // SAFETY: same contract as the caller's.
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: same contract as the caller's.
        unsafe { System.dealloc(ptr, layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        let _ = ALLOCS.try_with(|n| n.set(n.get() + 1));
        let _ = ALLOC_BYTES.try_with(|b| b.set(b.get() + new_size));
        // SAFETY: same contract as the caller's.
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

#[global_allocator]
static GLOBAL: Counting = Counting;

/// Current `(alloc_count, alloc_bytes)` on the calling thread.
pub(crate) fn current_thread_stats() -> (usize, usize) {
    (ALLOCS.with(Cell::get), ALLOC_BYTES.with(Cell::get))
}

/// Returns `(alloc_count, alloc_bytes)` performed by `f` on the calling thread.
pub(crate) fn alloc_stats_during(f: impl FnOnce()) -> (usize, usize) {
    let (a0, b0) = current_thread_stats();
    f();
    let (a1, b1) = current_thread_stats();
    (a1 - a0, b1 - b0)
}
