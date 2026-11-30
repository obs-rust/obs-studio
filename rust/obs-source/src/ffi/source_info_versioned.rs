//! `get_source_info2()` and `obs_enable_source_type()` over the core's source
//! type registry. The entries stay C: the private adapter in
//! `libobs/obs-source-info-lookup-fields.c.h` gives the count, an entry's
//! address, its unversioned ID and version, and its output flags; the lookup
//! returns the C entry's own address, which callers keep.
use crate::info_versioned::{self, TypeFlags, VersionedRegistry};
use core::ffi::{CStr, c_char, c_void};

unsafe extern "C" {
    fn obs_source_info_lookup_count() -> usize;
    fn obs_source_info_lookup_entry(index: usize) -> *mut c_void;
    fn obs_source_info_lookup_unversioned_id(info: *const c_void) -> *const c_char;
    fn obs_source_info_lookup_version(info: *const c_void) -> u32;
    fn obs_source_info_lookup_output_flags(info: *const c_void) -> u32;
    fn obs_source_info_lookup_set_output_flags(info: *mut c_void, flags: u32);
}

/// The live `obs->source_types` array, read through the adapter.
struct Core;

impl VersionedRegistry for Core {
    fn count(&mut self) -> usize {
        // SAFETY: get_source_info2's caller guarantees an initialized core,
        // as the C did; the adapter only reads `source_types.num`.
        unsafe { obs_source_info_lookup_count() }
    }

    fn unversioned_id(&mut self, index: usize) -> Option<&[u8]> {
        // SAFETY: `index` is below the count just read, so the entry is a
        // live element of `source_types`; its unversioned ID is NULL or a
        // NUL-terminated string the registry owns for as long as the type
        // is registered.
        unsafe {
            let id = obs_source_info_lookup_unversioned_id(obs_source_info_lookup_entry(index));
            (!id.is_null()).then(|| CStr::from_ptr(id).to_bytes())
        }
    }

    fn version(&mut self, index: usize) -> u32 {
        // SAFETY: `index` is below the count read for this entry, so it is
        // a live element of `source_types`.
        unsafe { obs_source_info_lookup_version(obs_source_info_lookup_entry(index)) }
    }
}

/// # Safety
/// OBS must be initialized, as for the C, and `unversioned_id` must be NULL
/// or a readable NUL-terminated string. Unlike the C, a NULL
/// `unversioned_id` finds nothing.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn get_source_info2(unversioned_id: *const c_char, ver: u32) -> *mut c_void {
    // SAFETY: a non-NULL `unversioned_id` is a NUL-terminated string
    // (contract above); the core reads it only where the C compares it.
    let id = (!unversioned_id.is_null())
        .then_some(move || unsafe { CStr::from_ptr(unversioned_id) }.to_bytes());
    match info_versioned::find(&mut Core, id, ver) {
        // SAFETY: `find` returned an index below the live count.
        Some(index) => unsafe { obs_source_info_lookup_entry(index) },
        None => core::ptr::null_mut(),
    }
}

/// One registered type's `output_flags`, through the adapter.
struct Info(*mut c_void);

impl TypeFlags for Info {
    fn output_flags(&mut self) -> u32 {
        // SAFETY: `self.0` is the entry get_source_info() just returned.
        unsafe { obs_source_info_lookup_output_flags(self.0) }
    }

    fn set_output_flags(&mut self, flags: u32) {
        // SAFETY: as above; the entry is owned by the registry and writable.
        unsafe { obs_source_info_lookup_set_output_flags(self.0, flags) }
    }
}

/// # Safety
/// OBS must be initialized, as for the C, and `name` must be NULL or a
/// readable NUL-terminated string. A NULL `name` finds no type and changes
/// nothing, as `get_source_info()` does since #4608.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_enable_source_type(name: *const c_char, enable: bool) {
    // SAFETY: the same contract as get_source_info().
    let info = unsafe { super::source_info_lookup::get_source_info(name) };
    if info.is_null() {
        return;
    }
    info_versioned::set_enabled(&mut Info(info), enable);
}
