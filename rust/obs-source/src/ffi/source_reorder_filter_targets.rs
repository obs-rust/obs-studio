//! `reorder_filter_targets()` (#6021), declared in `obs-internal.h` without
//! `EXPORT`, so the symbol stays hidden (`rust-hidden.d`).
//! `obs_source_filter_set_index()` calls it under `filter_mutex`. The list
//! and the targets are read and written through the adapters of
//! `obs-source-filter-set-order-fields.c.h`, which the Rust
//! `obs_source_filter_set_order()` already uses for the same reads and
//! writes.
use crate::filter_targets::{FilterTargets, reorder_filter_targets as reorder};
use core::ffi::c_void;
use core::ptr::NonNull;

unsafe extern "C" {
    fn obs_source_filter_set_order_count(source: *const c_void) -> usize;
    fn obs_source_filter_set_order_at(source: *const c_void, index: usize) -> *mut c_void;
    fn obs_source_filter_set_order_target(filter: *mut c_void, target: *mut c_void);
}

/// Constructed only for a live, non-NULL source whose `filter_mutex` the
/// caller holds.
struct Live {
    source: NonNull<c_void>,
}

impl FilterTargets for Live {
    type Filter = *mut c_void;
    fn count(&self) -> usize {
        // SAFETY: a live source, read under its held filter_mutex.
        unsafe { obs_source_filter_set_order_count(self.source.as_ptr()) }
    }
    fn filter(&self, index: usize) -> *mut c_void {
        // SAFETY: the core asks only below a count just read under the held
        // filter_mutex, the original C's contract for the array.
        unsafe { obs_source_filter_set_order_at(self.source.as_ptr(), index) }
    }
    fn set_target(&self, filter: *mut c_void, target: Option<*mut c_void>) {
        let target = target.unwrap_or(self.source.as_ptr());
        // SAFETY: an entry of the list (a live filter), written under the
        // held lock.
        unsafe { obs_source_filter_set_order_target(filter, target) }
    }
}

/// # Safety
/// `source` must be a live source with an initialized filter list whose
/// `filter_mutex` the caller holds, as for the original C. Its callers
/// never pass NULL; a NULL source writes nothing.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn reorder_filter_targets(source: *mut c_void) {
    if let Some(source) = NonNull::new(source) {
        reorder(&Live { source });
    }
}
