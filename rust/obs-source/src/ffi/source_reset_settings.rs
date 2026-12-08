//! `obs_source_reset_settings` over the C-owned source: opaque-pointer
//! conversion only; the decisions and their order live in the safe core.
use crate::reset_settings::{self, Source};
use core::ffi::{c_char, c_int, c_void};

unsafe extern "C" {
    fn obs_source_reset_settings_clear(source: *mut c_void);
    fn blog(level: c_int, format: *const c_char, ...);
}

/// A non-NULL live source and the caller's settings (NULL or live).
struct Borrowed {
    source: *mut c_void,
    settings: *mut c_void,
}

impl Source for Borrowed {
    fn clear_settings(&self) {
        // SAFETY: a non-NULL live source; its stored settings object may be
        // NULL, which obs_data_clear() accepts.
        unsafe { obs_source_reset_settings_clear(self.source) }
    }

    fn update(&self) {
        // SAFETY: a non-NULL live source and the caller's NULL or live
        // settings, exactly what obs_source_update() takes.
        unsafe { super::source_update::obs_source_update(self.source, self.settings) }
    }
}

/// # Safety
/// A non-NULL source must be live, with the settings object, data and
/// update callback its type gave it; `settings` is NULL or a live data
/// object.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_source_reset_settings(source: *mut c_void, settings: *mut c_void) {
    let borrowed = Borrowed { source, settings };
    reset_settings::reset_settings((!source.is_null()).then_some(&borrowed), |name| {
        // SAFETY: both strings are static and NUL terminated.
        unsafe { blog(400, c"%s: Null 'source' parameter".as_ptr(), name.as_ptr()) }
    });
}
