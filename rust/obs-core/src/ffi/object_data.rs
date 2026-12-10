//! Borrow the context data slot through the validity query's field adapter.
use core::ffi::c_void;
use core::ptr::NonNull;

unsafe extern "C" {
    fn obs_object_validity_field(obj: *const c_void) -> *const *mut c_void;
}

/// Return the object's data pointer without retaining or mutating it.
///
/// # Safety
/// A non-null object must begin with a live, readable obs_context_data, under
/// the same synchronization and lifetime rules as the original C query.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_obj_get_data(obj: *mut c_void) -> *mut c_void {
    let data = NonNull::new(obj).map(|obj| {
        // SAFETY: the object is non-null and its context data slot is readable.
        unsafe { *obs_object_validity_field(obj.as_ptr()) }
    });
    crate::object_data::object_data(data)
}
