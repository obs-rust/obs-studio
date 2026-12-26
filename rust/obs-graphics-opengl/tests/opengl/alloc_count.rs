//! A counting global allocator. One test executable can have only one, and this
//! is the one of the graphics category binary (`obs-tests-graphics`).
//!
//! It counts the Rust heap allocations of the calling thread, so tests that run
//! in parallel do not disturb each other. Every call goes to the system
//! allocator unchanged.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

struct Counting;

thread_local! {
    static ALLOCS: Cell<usize> = const { Cell::new(0) };
}

fn count() {
    // Not while the thread ends.
    let _ = ALLOCS.try_with(|n| n.set(n.get() + 1));
}

// SAFETY: forwards every call to the system allocator unchanged.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        count();
        // SAFETY: same contract as the caller's.
        unsafe { System.alloc(layout) }
    }
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        count();
        // SAFETY: same contract as the caller's.
        unsafe { System.alloc_zeroed(layout) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: same contract as the caller's.
        unsafe { System.dealloc(ptr, layout) }
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        count();
        // SAFETY: same contract as the caller's.
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

#[global_allocator]
static GLOBAL: Counting = Counting;

/// How many Rust heap allocations `run` makes on this thread.
pub fn allocations(run: impl FnOnce()) -> usize {
    let before = ALLOCS.with(Cell::get);
    run();
    ALLOCS.with(Cell::get) - before
}

/// Leaves the allocations of `run` out: the ones of a fake that is not under
/// test.
pub fn uncounted<T>(run: impl FnOnce() -> T) -> T {
    let before = ALLOCS.with(Cell::get);
    let result = run();
    ALLOCS.with(|n| n.set(before));
    result
}
