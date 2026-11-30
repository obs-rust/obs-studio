//! `get_new_filter_name()` and `filter_compatible()`, declared in
//! `obs-internal.h` without `EXPORT` (hidden through `rust-hidden.d`). The
//! by-name lookup, the release and the field read stay behind the adapters
//! of `obs-source-filter-name-fields.c.h`; the returned name is a bmem
//! allocation the caller frees with `bfree()`.
use core::ffi::{c_char, c_void};
use core::ptr;
use std::ffi::{CStr, CString};

use obs_util::ffi::bmem::bmemdup;

use crate::filter_name::{self, NewName, OutputFlags};

unsafe extern "C" {
    fn obs_source_filter_name_lookup(dst: *mut c_void, name: *const c_char) -> *mut c_void;
    fn obs_source_filter_name_release(filter: *mut c_void);
    fn obs_source_filter_name_output_flags(source: *const c_void) -> u32;
}

/// The live call: the destination and the caller's name, passed on as the
/// original passed them.
struct Live {
    dst: *mut c_void,
    name: *const c_char,
}

/// A filter the lookup returned, with its reference.
struct Filter(*mut c_void);

impl NewName for Live {
    type Filter = Filter;
    type Name = *mut c_char;
    fn name(&mut self) -> Option<CString> {
        // SAFETY: the ABI caller keeps a non-NULL name a live C string for
        // the call; it is read again now, as the C's dstr_printf() reads it.
        (!self.name.is_null()).then(|| unsafe { CStr::from_ptr(self.name) }.to_owned())
    }
    fn lookup(&mut self, candidate: Option<&CStr>) -> Option<Filter> {
        let candidate = candidate.map_or(ptr::null(), CStr::as_ptr);
        // SAFETY: the destination is passed on as the caller gave it, the
        // candidate is NULL or a C string live for the call.
        let filter = unsafe { obs_source_filter_name_lookup(self.dst, candidate) };
        (!filter.is_null()).then_some(Filter(filter))
    }
    fn release(&mut self, filter: Filter) {
        // SAFETY: the reference the lookup returned, released once.
        unsafe { obs_source_filter_name_release(filter.0) }
    }
    fn alloc(&mut self, name: &CStr) -> *mut c_char {
        let bytes = name.to_bytes_with_nul();
        // SAFETY: copies `bytes` (never empty: it holds the NUL) into a new
        // bmem allocation.
        unsafe { bmemdup(bytes.as_ptr().cast(), bytes.len()) }.cast()
    }
}

/// `char *get_new_filter_name(obs_source_t *dst, const char *name)`.
///
/// # Safety
/// As the original: `dst` is what `obs_source_get_filter_by_name()` accepts
/// and a non-NULL `name` is a live C string for the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn get_new_filter_name(dst: *mut c_void, name: *const c_char) -> *mut c_char {
    filter_name::new_filter_name(&mut Live { dst, name }).unwrap_or(ptr::null_mut())
}

/// A live source, read through the adapter.
#[derive(Clone, Copy)]
struct Source(*const c_void);

/// The field reads of `filter_compatible()`.
struct Fields;

impl OutputFlags for Fields {
    type Source = Source;
    fn output_flags(&self, source: Source) -> u32 {
        // SAFETY: the ABI caller passes live sources, as the original
        // dereferenced both.
        unsafe { obs_source_filter_name_output_flags(source.0) }
    }
}

/// `bool filter_compatible(obs_source_t *source, obs_source_t *filter)`.
///
/// # Safety
/// As the original: both are live sources.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn filter_compatible(source: *mut c_void, filter: *mut c_void) -> bool {
    filter_name::filter_compatible(&Fields, Source(source), Source(filter))
}
