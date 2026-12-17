//! Borrow atomic flag addresses from the real private C output layout.
use core::ffi::c_void;
use core::sync::atomic::{AtomicBool, Ordering};
use obs_util::ffi::tsan;

#[repr(C)]
pub struct Fields {
    pub active: *const bool,
    pub reconnecting: *const bool,
}

unsafe extern "C" {
    fn obs_output_active_fields(output: *const c_void) -> Fields;
}

/// # Safety
/// A non-null output must remain live with atomically accessed, aligned flags.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_output_active(output: *const c_void) -> bool {
    // SAFETY: the adapter borrows live flag addresses, or returns null fields.
    let fields = unsafe { obs_output_active_fields(output) };
    let active = if fields.active.is_null() {
        None
    } else {
        // SAFETY: the live C bool is aligned and accessed atomically by C writers.
        Some(load(unsafe {
            AtomicBool::from_ptr(fields.active.cast_mut())
        }))
    };
    crate::output_active::get(active, || {
        // SAFETY: non-null output supplies both flags; the core preserves C's lazy load.
        load(unsafe { AtomicBool::from_ptr(fields.reconnecting.cast_mut()) })
    })
}

/// `os_atomic_load_bool`. TSan does not see the Rust load, so it is told the
/// load acquires what the C writer's `os_atomic_set_bool` released: a caller
/// that saw the output go inactive reads what the end-capture thread wrote
/// before (#7016).
fn load(flag: &AtomicBool) -> bool {
    let value = flag.load(Ordering::SeqCst);
    tsan::acquire(flag);
    value
}
