//! `oracle_*` build of the extracted
//! `libobs/obs-video-start-ready-encoder-groups.c.h`
//! (oracle/video_start_ready_encoder_groups.c) and the real-named field
//! adapters of `libobs/obs-video-start-ready-encoder-groups-fields.c.h` over
//! one recording fixture (#7407).
//!
//! A case arms a fresh fixture: a core video whose ready list holds encoder
//! codes (`0..4`) and NULL entries ([`NONE`]), four encoders with real weak
//! controls (a dead one fails its upgrade), and two groups whose members
//! are the encoders that name them, in encoder order. The C original and a
//! candidate run on it through the real encoder exports and the real
//! `obs_video_pacing_group_starts()`; alignment goes to the oracle's
//! recorder under the real name.
//!
//! The trace names each lock (`L`, `l<g>`), unlock (`U`, `u<g>`) and
//! alignment (`a<e>`, with `!` when a group mutex is held or the core mutex
//! is not, `#` when the timestamp is not the group's start), each followed
//! by the summed strong and weak count changes so far (`[s<n>w<n>]`).
//!
//! One fixture is armed at a time per thread; the probe runs both sides in
//! turn on it.

use core::ffi::{c_char, c_void};

/// Most ready entries a case lists (`SR_LIST`).
pub const LIST: usize = 8;
/// Encoders in the fixture (`SR_ENCODERS`).
pub const ENCODERS: usize = 4;
/// Groups in the fixture (`SR_GROUPS`).
pub const GROUPS: usize = 2;
/// List code for a NULL entry; group code for no group.
pub const NONE: u8 = 0xff;

/// One run's starting state, mirroring `struct sr_case`.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SrCase {
    /// Ready entries: encoder codes, [`NONE`] for NULL.
    pub list: [u8; LIST],
    /// Entries listed, clamped to [`LIST`].
    pub count: u8,
    /// Extra slots allocated past `count`.
    pub spare: u8,
    /// Bit `e`: encoder `e` is dead (ignored for a group member).
    pub dead: u8,
    /// Each encoder's group, [`NONE`] for none.
    pub group_of: [u8; ENCODERS],
    /// Each group's `num_encoders_started`.
    pub started: [u32; GROUPS],
    /// Each group's `start_timestamp`.
    pub start: [u64; GROUPS],
    /// The frame time passed to the call.
    pub frame_time: u64,
}

impl Default for SrCase {
    fn default() -> Self {
        Self {
            list: [0; LIST],
            count: 0,
            spare: 0,
            dead: 0,
            group_of: [NONE; ENCODERS],
            started: [0; GROUPS],
            start: [0; GROUPS],
            frame_time: 0,
        }
    }
}

/// One run's outcome, mirroring `struct sr_result`.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SrResult {
    /// NUL-terminated trace.
    pub trace: [c_char; 256],
    /// Each encoder's strong count change.
    pub strong: [i32; ENCODERS],
    /// Each encoder's weak count change.
    pub weak: [i32; ENCODERS],
    /// Each group's start timestamp after the call.
    pub start: [u64; GROUPS],
    /// The list is empty with its storage kept.
    pub emptied: bool,
    /// Nothing else changed and no lock is held.
    pub untouched: bool,
}

impl Default for SrResult {
    fn default() -> Self {
        Self {
            trace: [0; 256],
            strong: [0; ENCODERS],
            weak: [0; ENCODERS],
            start: [0; GROUPS],
            emptied: false,
            untouched: false,
        }
    }
}

/// A candidate `obs_video_start_ready_encoder_groups(video, frame_time)`.
pub type DrainFn = unsafe extern "C" fn(video: *mut c_void, frame_time: u64);

unsafe extern "C" {
    /// Runs the original and `candidate` on `case`; 0 when they match, else
    /// 1 trace, 2 strong counts, 4 weak counts, 8 group starts, 16 list,
    /// 32 stray write or held lock.
    pub fn oracle_video_start_ready_encoder_groups_probe(
        candidate: DrainFn,
        case: *const SrCase,
    ) -> u32;
    /// Runs the original on `case`.
    pub fn oracle_video_start_ready_encoder_groups_original(
        case: *const SrCase,
        out: *mut SrResult,
    );
    /// The adapters reach the fixture's real fields.
    pub fn oracle_video_start_ready_encoder_groups_adapters() -> bool;
}
