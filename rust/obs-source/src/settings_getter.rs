//! The settings getter returns the source's settings with one added reference:
//! the stored object, or a merged copy while the deferred update callback
//! runs on another thread and a change waits for it (#8143).
use core::ffi::CStr;

/// `take` returns the reference the caller will own.
pub fn get<S, T: Default>(
    source: Option<S>,
    take: impl FnOnce(S) -> T,
    log: impl FnOnce(&'static CStr),
) -> T {
    match source {
        Some(source) => take(source),
        None => {
            log(c"obs_source_get_settings");
            T::default()
        }
    }
}
