//! `oracle_*` build of the extracted `libobs/obs-view-detach-outputs.c.h`
//! (oracle/view_detach_outputs.c) and the real-named field adapters of
//! `libobs/obs-view-detach-outputs-fields.c.h` over one recording fixture
//! core (#7366).
//!
//! A case arms a fresh fixture: a mix list, an outputs list, four video
//! pointers (code `0..4`), a foreign video (`FOREIGN`) and NULL (`NONE`),
//! a view code (`0`, `1`, or anything else for NULL). The C reference
//! ([`oracle_vd_original`]) and the Rust shim (`obs_view_detach_outputs`)
//! run on it; [`VdResult`] reports the outputs' videos after the run,
//! whether both locks were released, and whether nothing but an output's
//! video field changed. The lock recorders trace through
//! `oracle_view_trace`, so the trace names each lock step in order.
//!
//! One room is armed at a time per thread; the caller serializes (see
//! `tests/obs_core/view_detach_outputs_parity.rs`).

use core::ffi::c_void;

/// Most mixes a fixture holds (`VD_MIXES`).
pub const MIXES: usize = 16;
/// Most outputs a fixture holds (`VD_OUTPUTS`).
pub const OUTPUTS: usize = 4;
/// Video code for NULL.
pub const NONE: u8 = 0xff;
/// Video code for the foreign pointer no mix or output is meant to hold.
pub const FOREIGN: u8 = 0xfe;
/// View codes below this are fixture views (`vd_views[code]`); the rest are NULL.
pub const VIEWS: u8 = 2;

/// One run's starting state, mirroring `struct vd_case`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct VdCase {
    /// Number of mixes listed, clamped to [`MIXES`].
    pub mixes: u8,
    /// Each mix's video code (`NONE` = NULL, `0..4` a fixture video, else foreign).
    pub mix_video: [u8; MIXES],
    /// Each mix's view code (`0`, `1`, else NULL).
    pub mix_view: [u8; MIXES],
    /// Number of outputs linked, clamped to [`OUTPUTS`].
    pub outputs: u8,
    /// Each output's video code.
    pub output_video: [u8; OUTPUTS],
    /// The view passed to the call (`0`, `1`, else NULL).
    pub target: u8,
}

/// One run's outcome, mirroring `struct vd_result`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct VdResult {
    /// Each output's video code after the run.
    pub output_video: [u8; OUTPUTS],
    /// Both locks were released when the run ended.
    pub unlocked: bool,
    /// Nothing but an output's video field changed (the videos are compared
    /// in `output_video`, so any other byte differs).
    pub untouched: bool,
}

unsafe extern "C" {
    /// Arms a fresh fixture from `case`; closes any run left armed.
    pub fn oracle_vd_arm(case: *const VdCase);
    /// Closes the armed run and reports its outcome.
    pub fn oracle_vd_finish(out: *mut VdResult);
    /// Runs the original `obs_view_detach_outputs()` on `case`, whole.
    pub fn oracle_vd_original(case: *const VdCase, out: *mut VdResult);
    /// The fixture view pointer for `code` (NULL above [`VIEWS`]).
    pub fn oracle_vd_view(code: u8) -> *mut c_void;
}
