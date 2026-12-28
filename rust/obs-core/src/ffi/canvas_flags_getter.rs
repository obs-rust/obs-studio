//! Borrow the stored flags through the real C canvas layout.
use core::ffi::c_void;
use core::sync::atomic::AtomicU32;

/// Private field view supplied by the C adapter.
#[repr(C)]
pub struct Fields {
    pub flags: *const u32,
}

unsafe extern "C" {
    fn obs_canvas_flags_fields(canvas: *const c_void) -> Fields;
}

/// The flags of a canvas, for atomic access.
///
/// # Safety
/// `canvas` must be non-null and stay live for `'a`. While other threads may
/// use the canvas, its flags are only accessed through this module.
unsafe fn flags<'a>(canvas: *const c_void) -> &'a AtomicU32 {
    // SAFETY: the caller retains a live canvas; C borrows its flags field.
    let fields = unsafe { obs_canvas_flags_fields(canvas) };
    // SAFETY: the adapter returns the aligned uint32_t field of that live,
    // heap-allocated canvas; only its C type is const.
    unsafe { AtomicU32::from_ptr(fields.flags.cast_mut()) }
}

/// # Safety
/// `canvas` must be non-null and live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_canvas_get_flags(canvas: *const c_void) -> u32 {
    // SAFETY: the caller retains a live canvas.
    crate::canvas_flags_getter::stored_flags(unsafe { flags(canvas) })
}

/// # Safety
/// `canvas` must be non-null and live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_canvas_removed(canvas: *mut c_void) -> bool {
    // SAFETY: the caller retains a live canvas.
    crate::canvas_flags_getter::stored_removed(unsafe { flags(canvas) })
}

/// Replace the canvas's flags.
///
/// # Safety
/// `canvas` must be non-null and live.
pub(super) unsafe fn store_flags(canvas: *mut c_void, value: u32) {
    // SAFETY: the caller retains a live canvas.
    crate::canvas_flags_getter::store_flags(unsafe { flags(canvas) }, value);
}
