//! Thin C ABI read of the global profiler name store field.
use crate::profiler_name_store::store;
use core::ffi::c_void;
use core::ptr;

unsafe extern "C" {
    fn obs_core_profiler_name_store_field() -> *const *mut c_void;
}

/// Return the core's borrowed profiler name store.
///
/// # Safety
/// The core must be initialized and its name store must not be freed or
/// replaced concurrently. Only shutdown frees it, after its callers are done;
/// the store keeps its lifetime and ownership in C.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_get_profiler_name_store() -> *mut c_void {
    // SAFETY: the adapter returns the address of the initialized core's live
    // field. The store it holds is borrowed, never freed or inspected here.
    let reported = unsafe { *obs_core_profiler_name_store_field() };
    let reported = (!reported.is_null()).then_some(reported);
    store(reported).unwrap_or(ptr::null_mut())
}
