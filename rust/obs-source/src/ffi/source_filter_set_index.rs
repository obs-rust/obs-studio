//! `obs_source_filter_set_index()`; the filter list, the targets and the
//! signal stay behind the field adapters of
//! `obs-source-filter-set-index-fields.c.h`.
use crate::filter_set_order::{FilterChain, set_index};
use core::ffi::{CStr, c_char, c_int, c_void};
use core::ptr::NonNull;

unsafe extern "C" {
    fn obs_source_filter_set_index_lock(source: *mut c_void);
    fn obs_source_filter_set_index_count(source: *const c_void) -> usize;
    fn obs_source_filter_set_index_at(source: *const c_void, index: usize) -> *mut c_void;
    fn obs_source_filter_set_index_move(source: *mut c_void, from: usize, to: usize);
    fn obs_source_filter_set_index_target(filter: *mut c_void, target: *mut c_void);
    fn obs_source_filter_set_index_unlock(source: *mut c_void);
    fn obs_source_filter_set_index_signal(source: *mut c_void);
    fn blog(level: c_int, format: *const c_char, ...);
}

/// Constructed only for a live, non-NULL source.
struct Live {
    source: NonNull<c_void>,
}

impl FilterChain for Live {
    type Filter = *mut c_void;
    fn lock(&self) {
        // SAFETY: a live source owns an initialized filter_mutex.
        unsafe { obs_source_filter_set_index_lock(self.source.as_ptr()) }
    }
    fn count(&self) -> usize {
        // SAFETY: a live source, read under its filter_mutex.
        unsafe { obs_source_filter_set_index_count(self.source.as_ptr()) }
    }
    fn filter(&self, index: usize) -> *mut c_void {
        // SAFETY: the core asks only below a count read under the held
        // filter_mutex, the original C's contract for the array.
        unsafe { obs_source_filter_set_index_at(self.source.as_ptr(), index) }
    }
    fn move_filter(&self, from: usize, to: usize) {
        // SAFETY: `from` is below the count, under the held lock; `to` is the
        // caller's index, which the C did not bound either.
        unsafe { obs_source_filter_set_index_move(self.source.as_ptr(), from, to) }
    }
    fn set_target(&self, filter: *mut c_void, target: Option<*mut c_void>) {
        let target = target.unwrap_or(self.source.as_ptr());
        // SAFETY: an entry of the list, written under the held lock.
        unsafe { obs_source_filter_set_index_target(filter, target) }
    }
    fn unlock(&self) {
        // SAFETY: matches the lock the core took on this live source.
        unsafe { obs_source_filter_set_index_unlock(self.source.as_ptr()) }
    }
    fn signal(&self) {
        // SAFETY: a live source with its signal handler, after the unlock.
        unsafe { obs_source_filter_set_index_signal(self.source.as_ptr()) }
    }
}

fn null_log(function: &'static CStr, parameter: &'static CStr) {
    // SAFETY: static strings match the two %s arguments of the format.
    unsafe {
        blog(
            400,
            c"%s: Null '%s' parameter".as_ptr(),
            function.as_ptr(),
            parameter.as_ptr(),
        );
    }
}

/// # Safety
/// A non-NULL source must be live with an initialized filter list and
/// signal handler under the original libobs contract; a non-NULL filter is
/// moved only once it is found in that list, and `index` is the caller's
/// absolute position, checked no more than `da_move_item()` checked it.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_source_filter_set_index(
    source: *mut c_void,
    filter: *mut c_void,
    index: usize,
) {
    // No adapter runs until NULL has been rejected.
    let live = NonNull::new(source).map(|source| Live { source });
    let filter = (!filter.is_null()).then_some(filter);
    set_index(live.as_ref(), filter, index, null_log);
}
