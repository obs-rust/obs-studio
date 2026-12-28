//! Scalar display state accessors from `libobs/obs-display-state.c.h`.
//! Missing displays retain the C API's no-op setters and false getter.
use core::sync::atomic::{AtomicBool, Ordering};

/// Change only the enabled flag, if a display exists. The graphics thread
/// reads the flag while a caller changes it (#7956), so both are atomic.
pub fn set_enabled(enabled: Option<&AtomicBool>, value: bool) {
    if let Some(enabled) = enabled {
        enabled.store(value, Ordering::Relaxed);
    }
}

/// Read the enabled flag; a missing display is disabled.
pub fn enabled(value: Option<&AtomicBool>) -> bool {
    value.is_some_and(|enabled| enabled.load(Ordering::Relaxed))
}

/// Store the packed color unchanged, including all alpha bits.
pub fn set_background_color(color: Option<&mut u32>, value: u32) {
    if let Some(color) = color {
        *color = value;
    }
}
