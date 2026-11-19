//! C retains the global core, its layout, and the existing recursive mutex.
use core::ffi::c_int;

unsafe extern "C" {
    fn obs_hotkey_background_state_lock() -> bool;
    fn obs_hotkey_background_state_unlock();
    fn obs_hotkey_background_state_read_state() -> c_int;
    fn obs_hotkey_background_state_read_flags() -> u32;
}

struct Native;
impl crate::background_state::Backend for Native {
    fn lock(&mut self) -> bool {
        // SAFETY: the C adapter checks core presence through the existing lock.
        unsafe { obs_hotkey_background_state_lock() }
    }
    fn state(&mut self) -> i32 {
        // SAFETY: query calls this only while the existing C mutex is held.
        unsafe { obs_hotkey_background_state_read_state() }
    }
    fn flags(&mut self) -> u32 {
        // SAFETY: query calls this only while the existing C mutex is held.
        unsafe { obs_hotkey_background_state_read_flags() }
    }
    fn unlock(&mut self) {
        // SAFETY: query releases a successful lock exactly once.
        unsafe { obs_hotkey_background_state_unlock() };
    }
}

/// # Safety
/// Non-NULL flags must be writable for one uint32_t for the duration of the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_hotkeys_get_background_state(flags: *mut u32) -> c_int {
    // SAFETY: the private static-link entry has the identical output contract.
    unsafe { obs_hotkeys_get_background_state_rust(flags) }
}

/// Private static-link entry, so recording fixtures cannot bind to a dylib query.
///
/// # Safety
/// Identical optional writable-output contract to obs_hotkeys_get_background_state.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_hotkeys_get_background_state_rust(flags: *mut u32) -> c_int {
    let flags = (!flags.is_null()).then_some(|value| {
        // SAFETY: the checked output is writable. A raw write also accepts
        // uninitialized C output storage, without first creating a reference.
        unsafe { flags.write(value) };
    });
    crate::background_state::query(&mut Native, flags)
}
