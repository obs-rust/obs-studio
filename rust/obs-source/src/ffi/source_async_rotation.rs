//! Convert the opaque source handle through its private C field accessor.
use core::ffi::{c_long, c_void};
use core::sync::atomic::{AtomicI32, AtomicI64, Ordering};

unsafe extern "C" {
    fn obs_source_async_rotation_fields(source: *mut c_void) -> *mut c_long;
}

/// # Safety
/// A non-null source must be live and writable under the original C contract.
#[allow(
    clippy::unnecessary_cast,
    reason = "C long is i32 on Windows and i64 on 64-bit Unix"
)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_source_set_async_rotation(source: *mut c_void, rotation: c_long) {
    if source.is_null() {
        return;
    }
    let rotation = crate::async_rotation::normalize(rotation as i64) as c_long;
    // SAFETY: null is rejected before C takes a member address; the caller
    // supplies a live source. The graphics thread reads the rotation while
    // it renders (#7956), with `os_atomic_load_long()`, so the store is
    // atomic too: a C long is 32 bits on LLP64 hosts and 64 bits elsewhere,
    // and has the size and alignment of the atomic type of its width.
    unsafe {
        let field = obs_source_async_rotation_fields(source);
        if size_of::<c_long>() == size_of::<i32>() {
            (*field.cast::<AtomicI32>()).store(rotation as i32, Ordering::SeqCst);
        } else {
            (*field.cast::<AtomicI64>()).store(rotation as i64, Ordering::SeqCst);
        }
    }
}
