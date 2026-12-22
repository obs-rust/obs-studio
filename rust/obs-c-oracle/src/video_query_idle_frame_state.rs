//! `oracle_*` build of the extracted
//! `libobs/obs-video-query-idle-frame-state.c.h`
//! (oracle/video_query_idle_frame_state.c) and the real-named field adapters
//! of `libobs/obs-video-query-idle-frame-state-fields.c.h` over one
//! recording fixture core (#7439).
//!
//! A case arms a fresh fixture: the core data's valid flag, four displays
//! linked from `first_display` in a case-given order (each enabled or not)
//! and the draw and rendered callback counts. The C original and a candidate
//! run on it, reaching the mutexes and `obs_display_enabled()` through
//! recorders.
//!
//! The trace names each lock (`D` displays, `C` callbacks), unlock (`d`,
//! `c`) and enabled read (`e<i>`); `!` marks a nested lock, an unlock of a
//! mutex that is not held, or an enabled read outside `displays_mutex`.
//!
//! One fixture is armed at a time per thread; the probe runs both sides in
//! turn on it.

use core::ffi::c_char;

/// Displays in the fixture (`QI_DISPLAYS`).
pub const DISPLAYS: usize = 4;
/// `saw` code for a NULL `saw_display` (`QI_SAW_NULL`).
pub const SAW_NULL: u8 = 2;

/// Index of each entry in `oracle_video_query_idle_frame_state_layout`, in
/// the C's order.
pub const LAYOUT_NAMES: [&str; 6] = [
    "sizeof(struct obs_video_idle_frame_state)",
    "alignof(struct obs_video_idle_frame_state)",
    "offsetof(struct obs_video_idle_frame_state, display_managed)",
    "offsetof(struct obs_video_idle_frame_state, enabled_displays)",
    "offsetof(struct obs_video_idle_frame_state, draw_callbacks)",
    "offsetof(struct obs_video_idle_frame_state, rendered_callbacks)",
];

/// One run's starting state, mirroring `struct qi_case`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct QiCase {
    /// `obs->data.valid`.
    pub valid: bool,
    /// Display codes linked from `first_display`, in this order.
    pub order: [u8; DISPLAYS],
    /// Displays linked, clamped to [`DISPLAYS`].
    pub count: u8,
    /// Bit `i`: display `i` is enabled.
    pub enabled: u8,
    /// `*saw_display` before the call: 0 false, 1 true, [`SAW_NULL`] NULL.
    pub saw: u8,
    /// `obs->data.draw_callbacks.num`.
    pub draw_callbacks: u32,
    /// `obs->data.rendered_callbacks.num`.
    pub rendered_callbacks: u32,
}

/// `struct obs_video_idle_frame_state`, as the candidate returns it.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct QiState {
    pub display_managed: bool,
    pub enabled_displays: usize,
    pub draw_callbacks: usize,
    pub rendered_callbacks: usize,
}

/// One run's outcome, mirroring `struct qi_result`.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct QiResult {
    /// NUL-terminated trace.
    pub trace: [c_char; 128],
    /// The returned state.
    pub state: QiState,
    /// `*saw_display` after the call, coded as in [`QiCase::saw`].
    pub saw: u8,
    /// Nothing changed and no lock is held.
    pub untouched: bool,
}

impl Default for QiResult {
    fn default() -> Self {
        Self {
            trace: [0; 128],
            state: QiState::default(),
            saw: 0,
            untouched: false,
        }
    }
}

/// A candidate `obs_video_query_idle_frame_state(saw_display)`.
pub type QueryFn = unsafe extern "C" fn(saw_display: *mut bool) -> QiState;

unsafe extern "C" {
    /// Runs the original and `candidate` on `case`; 0 when they match, else
    /// 1 trace, 2 state, 4 `saw_display`, 8 stray write or held lock.
    pub fn oracle_video_query_idle_frame_state_probe(
        candidate: QueryFn,
        case: *const QiCase,
    ) -> u32;
    /// Runs the original on `case`.
    pub fn oracle_video_query_idle_frame_state_original(case: *const QiCase, out: *mut QiResult);
    /// The adapters reach the fixture's real fields.
    pub fn oracle_video_query_idle_frame_state_adapters() -> bool;
    /// The entry named `LAYOUT_NAMES[which]`; `usize::MAX` out of range.
    pub fn oracle_video_query_idle_frame_state_layout(which: usize) -> usize;
}
