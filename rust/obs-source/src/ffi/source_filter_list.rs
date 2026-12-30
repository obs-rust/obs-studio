//! The adapters over a source's filter list that the shims share
//! (`obs-source-filter-list-fields.c.h`). Each caller keeps the source alive
//! and reads the list only between lock and unlock, at indexes below a count
//! read under the lock.
use core::ffi::c_void;

unsafe extern "C" {
    pub(super) fn obs_source_filters_lock(source: *mut c_void);
    pub(super) fn obs_source_filters_unlock(source: *mut c_void);
    pub(super) fn obs_source_filters_count(source: *const c_void) -> usize;
    pub(super) fn obs_source_filters_at(source: *const c_void, index: usize) -> *mut c_void;
}
