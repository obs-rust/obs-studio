//! Borrow the C-owned source control and native weak-addref primitive.
use crate::get_weak::{self, Source};
use core::ffi::c_void;
use core::ptr::NonNull;

unsafe extern "C" {
    fn obs_source_get_weak_control(source: *const c_void) -> *mut c_void;
    fn obs_source_get_weak_addref(weak: *mut c_void);
}

struct BorrowedSource(NonNull<c_void>);
impl Source for BorrowedSource {
    type Handle = NonNull<c_void>;
    fn control(&self) -> Option<Self::Handle> {
        // SAFETY: construction rejects NULL before this C-owned projection;
        // the caller keeps the source and its context live throughout the call.
        NonNull::new(unsafe { obs_source_get_weak_control(self.0.as_ptr()) })
    }
    fn weak_addref(&self, weak: Option<Self::Handle>) {
        // SAFETY: control came from the live source. The real native primitive
        // accepts NULL and changes only the native-width weak counter atomically.
        unsafe { obs_source_get_weak_addref(weak.map_or(core::ptr::null_mut(), NonNull::as_ptr)) }
    }
}

/// # Safety
/// A non-null source and its control block must remain live throughout the
/// call. The returned weak reference must be released by the existing C API.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_source_get_weak_source(source: *mut c_void) -> *mut c_void {
    let source = NonNull::new(source).map(BorrowedSource);
    get_weak::get_weak(source.as_ref()).map_or(core::ptr::null_mut(), NonNull::as_ptr)
}
