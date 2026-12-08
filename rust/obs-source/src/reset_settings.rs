//! Safe core of `libobs/obs-source-reset-settings.c.h`: replace a source's
//! settings with new ones.
//!
//! The source and its settings object stay C-owned; the shim clears the
//! stored object through the live adapter `obs-source-reset-settings-fields.c.h`
//! and then runs the (already ported) `obs_source_update()`. No lock is
//! taken, as in C.

#![deny(
    clippy::arithmetic_side_effects,
    clippy::as_conversions,
    clippy::indexing_slicing,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::todo,
    clippy::unimplemented,
    clippy::unreachable
)]

use core::ffi::CStr;

/// What `obs_source_reset_settings()` does to a valid source, in the order
/// the C did it.
pub trait Source {
    /// `obs_data_clear(context.settings)`.
    fn clear_settings(&self);
    /// `obs_source_update(source, settings)` with the caller's settings.
    fn update(&self);
}

/// `obs_source_reset_settings()`: a NULL source (`None`) logs through `log`
/// and does nothing else. Otherwise the stored settings are emptied first,
/// then the caller's settings (NULL included) go through `obs_source_update()`.
/// The clear comes first even when the caller passes the source's own
/// settings object, so that call ends with empty settings.
pub fn reset_settings(source: Option<&impl Source>, log: impl FnOnce(&'static CStr)) {
    let Some(source) = source else {
        log(c"obs_source_reset_settings");
        return;
    };
    source.clear_settings();
    source.update();
}
