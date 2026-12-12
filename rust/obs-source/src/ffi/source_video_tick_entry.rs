//! C ABI for `libobs/obs-source-video-tick-entry.c.h`:
//! `obs_source_video_tick()`, which the video thread runs once a frame for
//! every source. `obs-internal.h` declares it without `EXPORT`, so the shim
//! stays hidden (`rust-hidden.d`).
//!
//! Runs the safe core ([`crate::video_tick_entry`]) over the C-owned
//! source: the validity check, every field read and store, the three counts
//! and every step it dispatches to (`obs_transition_tick()`, `async_tick()`,
//! `process_media_actions()`, `obs_source_deferred_update()`,
//! `gs_texrender_reset()`, the show, hide, activate and deactivate steps and
//! the plugin's `video_tick`) are one access each through the adapters of
//! `obs-source-video-tick-entry-fields.c.h`, and so are the filter lock and
//! the filter references the walk takes and drops (#6497). The counts are
//! the C's `long`, widened to `i64`.
//!
//! No intentional differences from C.

use core::ffi::{c_int, c_long, c_void};
use core::ptr::NonNull;

use crate::video_tick_entry::{self, Host};

unsafe extern "C" {
    fn obs_source_video_tick_entry_valid(source: *const c_void) -> bool;
    fn obs_source_video_tick_entry_type(source: *const c_void) -> c_int;
    fn obs_source_video_tick_entry_transition_tick(source: *mut c_void, seconds: f32);
    fn obs_source_video_tick_entry_flags(source: *const c_void) -> u32;
    fn obs_source_video_tick_entry_async_tick(source: *mut c_void);
    fn obs_source_video_tick_entry_media_actions(source: *mut c_void);
    fn obs_source_video_tick_entry_defer_update_count(source: *mut c_void) -> c_long;
    fn obs_source_video_tick_entry_deferred_update(source: *mut c_void);
    fn obs_source_video_tick_entry_has_filter_texrender(source: *const c_void) -> bool;
    fn obs_source_video_tick_entry_reset_filter_texrender(source: *mut c_void);
    fn obs_source_video_tick_entry_show_refs(source: *mut c_void) -> c_long;
    fn obs_source_video_tick_entry_showing(source: *const c_void) -> bool;
    fn obs_source_video_tick_entry_show(source: *mut c_void);
    fn obs_source_video_tick_entry_hide(source: *mut c_void);
    fn obs_source_video_tick_entry_set_showing(source: *mut c_void, showing: bool);
    fn obs_source_video_tick_entry_activate_refs(source: *mut c_void) -> c_long;
    fn obs_source_video_tick_entry_active(source: *const c_void) -> bool;
    fn obs_source_video_tick_entry_activate(source: *mut c_void);
    fn obs_source_video_tick_entry_deactivate(source: *mut c_void);
    fn obs_source_video_tick_entry_set_active(source: *mut c_void, active: bool);
    fn obs_source_video_tick_entry_filter_count(source: *const c_void) -> usize;
    fn obs_source_video_tick_entry_lock_filters(source: *mut c_void);
    fn obs_source_video_tick_entry_unlock_filters(source: *mut c_void);
    fn obs_source_video_tick_entry_filter_get_ref(
        source: *const c_void,
        index: usize,
    ) -> *mut c_void;
    fn obs_source_video_tick_entry_release_filter(filter: *mut c_void);
    fn obs_source_video_tick_entry_has_data(source: *const c_void) -> bool;
    fn obs_source_video_tick_entry_has_video_tick(source: *const c_void) -> bool;
    fn obs_source_video_tick_entry_call_video_tick(source: *mut c_void, seconds: f32);
    fn obs_source_video_tick_entry_clear_async_rendered(source: *mut c_void);
    fn obs_source_video_tick_entry_clear_deinterlace_rendered(source: *mut c_void);
}

/// A non-NULL source as the C passes it; only the adapters dereference it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Source(NonNull<c_void>);

impl Source {
    /// A non-NULL C source.
    pub fn from_raw(ptr: NonNull<c_void>) -> Self {
        Self(ptr)
    }

    /// The C source.
    pub fn as_raw(self) -> NonNull<c_void> {
        self.0
    }

    fn ptr(self) -> *mut c_void {
        self.0.as_ptr()
    }
}

/// The C's `long` as the core's `i64`: the same type on 64-bit Unix,
/// `i32` on Windows.
#[allow(
    clippy::useless_conversion,
    reason = "c_long is i64 on 64-bit Unix and i32 on Windows"
)]
fn widen(n: c_long) -> i64 {
    i64::from(n)
}

/// libobs.
#[derive(Clone, Copy, Debug, Default)]
pub struct Libobs;

// SAFETY (every method): `source` is the caller's live, non-null source (the
// validity check takes NULL), or one of its filters, and an index below the
// count read before, as the core calls them; on the video thread.
impl Host for Libobs {
    type Source = Source;

    fn valid(&self, source: Option<Source>) -> bool {
        let ptr = source.map_or(core::ptr::null_mut(), Source::ptr);
        // SAFETY: the check takes NULL.
        unsafe { obs_source_video_tick_entry_valid(ptr) }
    }
    fn source_type(&self, source: Source) -> i32 {
        // SAFETY: a live source.
        unsafe { obs_source_video_tick_entry_type(source.ptr()) }
    }
    fn transition_tick(&self, source: Source, seconds: f32) {
        // SAFETY: a live source.
        unsafe { obs_source_video_tick_entry_transition_tick(source.ptr(), seconds) }
    }
    fn output_flags(&self, source: Source) -> u32 {
        // SAFETY: a live source.
        unsafe { obs_source_video_tick_entry_flags(source.ptr()) }
    }
    fn async_tick(&self, source: Source) {
        // SAFETY: a live source with OBS_SOURCE_ASYNC.
        unsafe { obs_source_video_tick_entry_async_tick(source.ptr()) }
    }
    fn process_media_actions(&self, source: Source) {
        // SAFETY: a live source.
        unsafe { obs_source_video_tick_entry_media_actions(source.ptr()) }
    }
    fn defer_update_count(&self, source: Source) -> i64 {
        // SAFETY: a live source.
        widen(unsafe { obs_source_video_tick_entry_defer_update_count(source.ptr()) })
    }
    fn deferred_update(&self, source: Source) {
        // SAFETY: a live source.
        unsafe { obs_source_video_tick_entry_deferred_update(source.ptr()) }
    }
    fn has_filter_texrender(&self, source: Source) -> bool {
        // SAFETY: a live source.
        unsafe { obs_source_video_tick_entry_has_filter_texrender(source.ptr()) }
    }
    fn reset_filter_texrender(&self, source: Source) {
        // SAFETY: a live source; the reset takes NULL too.
        unsafe { obs_source_video_tick_entry_reset_filter_texrender(source.ptr()) }
    }
    fn show_refs(&self, source: Source) -> i64 {
        // SAFETY: a live source.
        widen(unsafe { obs_source_video_tick_entry_show_refs(source.ptr()) })
    }
    fn showing(&self, source: Source) -> bool {
        // SAFETY: a live source.
        unsafe { obs_source_video_tick_entry_showing(source.ptr()) }
    }
    fn show_source(&self, source: Source) {
        // SAFETY: a live source or one of its filters.
        unsafe { obs_source_video_tick_entry_show(source.ptr()) }
    }
    fn hide_source(&self, source: Source) {
        // SAFETY: a live source or one of its filters.
        unsafe { obs_source_video_tick_entry_hide(source.ptr()) }
    }
    fn set_showing(&self, source: Source, showing: bool) {
        // SAFETY: a live source.
        unsafe { obs_source_video_tick_entry_set_showing(source.ptr(), showing) }
    }
    fn activate_refs(&self, source: Source) -> i64 {
        // SAFETY: a live source.
        widen(unsafe { obs_source_video_tick_entry_activate_refs(source.ptr()) })
    }
    fn active(&self, source: Source) -> bool {
        // SAFETY: a live source.
        unsafe { obs_source_video_tick_entry_active(source.ptr()) }
    }
    fn activate_source(&self, source: Source) {
        // SAFETY: a live source or one of its filters.
        unsafe { obs_source_video_tick_entry_activate(source.ptr()) }
    }
    fn deactivate_source(&self, source: Source) {
        // SAFETY: a live source or one of its filters.
        unsafe { obs_source_video_tick_entry_deactivate(source.ptr()) }
    }
    fn set_active(&self, source: Source, active: bool) {
        // SAFETY: a live source.
        unsafe { obs_source_video_tick_entry_set_active(source.ptr(), active) }
    }
    fn lock_filters(&self, source: Source) {
        // SAFETY: a live source; the core unlocks it before any step.
        unsafe { obs_source_video_tick_entry_lock_filters(source.ptr()) }
    }
    fn unlock_filters(&self, source: Source) {
        // SAFETY: a live source whose filter lock this thread holds.
        unsafe { obs_source_video_tick_entry_unlock_filters(source.ptr()) }
    }
    fn filter_count(&self, source: Source) -> usize {
        // SAFETY: a live source.
        unsafe { obs_source_video_tick_entry_filter_count(source.ptr()) }
    }
    fn filter_get_ref(&self, source: Source, index: usize) -> Option<Source> {
        // SAFETY: a live source, its filter lock held and `index` below the
        // count read in it; the filter list holds no NULL.
        let filter = unsafe { obs_source_video_tick_entry_filter_get_ref(source.ptr(), index) };
        NonNull::new(filter).map(Source)
    }
    fn release_filter(&self, filter: Source) {
        // SAFETY: a reference filter_get_ref took, released once.
        unsafe { obs_source_video_tick_entry_release_filter(filter.ptr()) }
    }
    fn has_data(&self, source: Source) -> bool {
        // SAFETY: a live source.
        unsafe { obs_source_video_tick_entry_has_data(source.ptr()) }
    }
    fn has_video_tick(&self, source: Source) -> bool {
        // SAFETY: a live source.
        unsafe { obs_source_video_tick_entry_has_video_tick(source.ptr()) }
    }
    fn call_video_tick(&self, source: Source, seconds: f32) {
        // SAFETY: a live source whose data and callback were just checked.
        unsafe { obs_source_video_tick_entry_call_video_tick(source.ptr(), seconds) }
    }
    fn clear_async_rendered(&self, source: Source) {
        // SAFETY: a live source.
        unsafe { obs_source_video_tick_entry_clear_async_rendered(source.ptr()) }
    }
    fn clear_deinterlace_rendered(&self, source: Source) {
        // SAFETY: a live source.
        unsafe { obs_source_video_tick_entry_clear_deinterlace_rendered(source.ptr()) }
    }
}

/// `obs_source_video_tick(source, seconds)`.
///
/// # Safety
/// `source` is NULL or a live source, ticked on the video thread.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_source_video_tick(source: *mut c_void, seconds: f32) {
    video_tick_entry::video_tick(&Libobs, NonNull::new(source).map(Source), seconds);
}
