//! Source layout stays in C; canvas acquisition uses the existing weak API.
//! Unlike the C, the weak reference is the call's own: the source's can be
//! dropped at any time (#7743).
use core::ffi::c_void;

unsafe extern "C" {
    fn obs_source_canvas_getter_weak(source: *const c_void) -> *mut c_void;
    fn obs_weak_canvas_get_canvas(weak: *mut c_void) -> *mut c_void;
    fn obs_weak_canvas_release(weak: *mut c_void);
}

/// # Safety
/// Source must be non-null and live throughout this call. The caller owns the returned strong canvas reference.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_source_get_canvas(source: *const c_void) -> *mut c_void {
    assert!(!source.is_null(), "obs_source_get_canvas requires a source");
    // SAFETY: reject NULL before the private C field accessor; caller retains source.
    let weak = unsafe { obs_source_canvas_getter_weak(source) };
    let canvas = crate::canvas_getter::get(weak, |weak| {
        // SAFETY: the accessor's reference keeps the weak control. The existing
        // API accepts NULL, rejects expired controls and acquires exactly one
        // strong reference.
        unsafe { obs_weak_canvas_get_canvas(weak) }
    });
    // SAFETY: drops the accessor's reference; NULL is accepted.
    unsafe { obs_weak_canvas_release(weak) };
    canvas
}
