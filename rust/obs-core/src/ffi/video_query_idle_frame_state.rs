//! `obs_video_query_idle_frame_state()` over C-owned state: the core data's
//! valid flag, the display list and `displays_mutex`, and the draw and
//! rendered callback counts and `draw_callbacks_mutex`, behind the private
//! adapters of `libobs/obs-video-query-idle-frame-state-fields.c.h`.
//!
//! Declared in `libobs/obs-video-idle-skip.h` without `EXPORT`, so the shim
//! stays hidden (`rust-hidden.d/obs-core-video_query_idle_frame_state.txt`).
//! The result crosses by value as a `#[repr(C)]` mirror whose layout Tier 2
//! checks against the C. The order of every lock and read is the safe
//! core's ([`crate::video_query_idle_frame_state::query`]).
use core::ffi::c_void;
use core::ptr::NonNull;

use crate::video_query_idle_frame_state::{self as idle_frame, IdleFrameState};

/// `struct obs_video_idle_frame_state` (`obs-video-idle-skip.h`).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[allow(non_camel_case_types)]
pub struct obs_video_idle_frame_state {
    pub display_managed: bool,
    pub enabled_displays: usize,
    pub draw_callbacks: usize,
    pub rendered_callbacks: usize,
}

impl From<IdleFrameState> for obs_video_idle_frame_state {
    fn from(s: IdleFrameState) -> Self {
        Self {
            display_managed: s.display_managed,
            enabled_displays: s.enabled_displays,
            draw_callbacks: s.draw_callbacks,
            rendered_callbacks: s.rendered_callbacks,
        }
    }
}

unsafe extern "C" {
    fn obs_video_query_idle_frame_state_valid() -> bool;
    fn obs_video_query_idle_frame_state_displays_lock();
    fn obs_video_query_idle_frame_state_displays_unlock();
    fn obs_video_query_idle_frame_state_first_display() -> *mut c_void;
    fn obs_video_query_idle_frame_state_next_display(display: *const c_void) -> *mut c_void;
    fn obs_video_query_idle_frame_state_display_enabled(display: *mut c_void) -> bool;
    fn obs_video_query_idle_frame_state_callbacks_lock();
    fn obs_video_query_idle_frame_state_callbacks_unlock();
    fn obs_video_query_idle_frame_state_draw_callbacks() -> usize;
    fn obs_video_query_idle_frame_state_rendered_callbacks() -> usize;
}

struct LibobsHost;

impl idle_frame::Host for LibobsHost {
    type Display = NonNull<c_void>;

    fn valid(&mut self) -> bool {
        // SAFETY: the live core (the caller's contract); a plain read, as in C.
        unsafe { obs_video_query_idle_frame_state_valid() }
    }
    fn lock_displays(&mut self) {
        // SAFETY: the live core's displays_mutex, not held by this thread.
        unsafe { obs_video_query_idle_frame_state_displays_lock() }
    }
    fn unlock_displays(&mut self) {
        // SAFETY: called once, after `lock_displays`.
        unsafe { obs_video_query_idle_frame_state_displays_unlock() }
    }
    fn first_display(&mut self) -> Option<NonNull<c_void>> {
        // SAFETY: read under displays_mutex, which `lock_displays` holds.
        NonNull::new(unsafe { obs_video_query_idle_frame_state_first_display() })
    }
    fn next_display(&mut self, display: NonNull<c_void>) -> Option<NonNull<c_void>> {
        // SAFETY: a listed display, read under displays_mutex.
        NonNull::new(unsafe { obs_video_query_idle_frame_state_next_display(display.as_ptr()) })
    }
    fn display_enabled(&mut self, display: NonNull<c_void>) -> bool {
        // SAFETY: a listed display, read under displays_mutex.
        unsafe { obs_video_query_idle_frame_state_display_enabled(display.as_ptr()) }
    }
    fn lock_callbacks(&mut self) {
        // SAFETY: the live core's draw_callbacks_mutex, not held by this
        // thread; displays_mutex is not held either.
        unsafe { obs_video_query_idle_frame_state_callbacks_lock() }
    }
    fn unlock_callbacks(&mut self) {
        // SAFETY: called once, after `lock_callbacks`.
        unsafe { obs_video_query_idle_frame_state_callbacks_unlock() }
    }
    fn draw_callbacks(&mut self) -> usize {
        // SAFETY: read under draw_callbacks_mutex, which `lock_callbacks` holds.
        unsafe { obs_video_query_idle_frame_state_draw_callbacks() }
    }
    fn rendered_callbacks(&mut self) -> usize {
        // SAFETY: read under draw_callbacks_mutex, which `lock_callbacks` holds.
        unsafe { obs_video_query_idle_frame_state_rendered_callbacks() }
    }
}

/// Snapshot the display and callback state for `output_frames()`.
///
/// # Safety
/// As for the C function: the core is live, this thread holds neither
/// `displays_mutex` nor `draw_callbacks_mutex`, and `saw_display` is NULL or
/// points to a `bool` this thread may read and write for the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_video_query_idle_frame_state(
    saw_display: *mut bool,
) -> obs_video_idle_frame_state {
    // SAFETY: NULL becomes None; otherwise the caller guarantees a writable
    // bool for the call, borrowed only for it.
    let saw_display = unsafe { saw_display.as_mut() };
    idle_frame::query(&mut LibobsHost, saw_display).into()
}
