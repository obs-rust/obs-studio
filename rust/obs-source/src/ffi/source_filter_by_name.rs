//! `obs_source_get_filter_by_name()`; the filter list, each filter's name
//! and its reference stay behind the field adapters of
//! `obs-source-filter-by-name-fields.c.h`.
use crate::filter_by_name::{FilterList, get_filter_by_name};
use core::ffi::{CStr, c_char, c_int, c_void};
use core::ptr::NonNull;

unsafe extern "C" {
    fn obs_source_filter_by_name_lock(source: *mut c_void);
    fn obs_source_filter_by_name_count(source: *const c_void) -> usize;
    fn obs_source_filter_by_name_at(source: *const c_void, index: usize) -> *mut c_void;
    fn obs_source_filter_by_name_name(filter: *const c_void) -> *const c_char;
    fn obs_source_filter_by_name_ref(filter: *mut c_void) -> *mut c_void;
    fn obs_source_filter_by_name_unlock(source: *mut c_void);
    fn blog(level: c_int, format: *const c_char, ...);
}

/// Constructed only for a live, non-NULL source.
struct Live {
    source: NonNull<c_void>,
}

impl FilterList for Live {
    type Filter = *mut c_void;
    fn lock(&self) {
        // SAFETY: a live source owns an initialized filter_mutex.
        unsafe { obs_source_filter_by_name_lock(self.source.as_ptr()) }
    }
    fn count(&self) -> usize {
        // SAFETY: a live source, read under its filter_mutex.
        unsafe { obs_source_filter_by_name_count(self.source.as_ptr()) }
    }
    fn filter(&self, index: usize) -> *mut c_void {
        // SAFETY: the core asks only below a count read under the held
        // filter_mutex, the original C's contract for the array.
        unsafe { obs_source_filter_by_name_at(self.source.as_ptr(), index) }
    }
    fn name(&self, filter: *mut c_void) -> Option<&CStr> {
        // SAFETY: an entry of the list, under the held lock; the C read the
        // same field, and a NULL name never matches here.
        let name = unsafe { obs_source_filter_by_name_name(filter) };
        (!name.is_null()).then(|| unsafe { CStr::from_ptr(name) })
    }
    fn get_ref(&self, filter: *mut c_void) -> Option<*mut c_void> {
        // SAFETY: an entry of the list, under the held lock.
        let filter = unsafe { obs_source_filter_by_name_ref(filter) };
        (!filter.is_null()).then_some(filter)
    }
    fn unlock(&self) {
        // SAFETY: matches the lock the core took on this live source.
        unsafe { obs_source_filter_by_name_unlock(self.source.as_ptr()) }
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
/// A non-NULL source must be live with an initialized filter list under the
/// original libobs contract; a non-NULL name is only read, never written.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_source_get_filter_by_name(
    source: *mut c_void,
    name: *const c_char,
) -> *mut c_void {
    // No adapter runs until NULL has been rejected.
    let live = NonNull::new(source).map(|source| Live { source });
    // SAFETY: the caller's NUL-terminated name, or NULL.
    let name = (!name.is_null()).then(|| unsafe { CStr::from_ptr(name) });
    get_filter_by_name(live.as_ref(), name, null_log).unwrap_or(core::ptr::null_mut())
}
