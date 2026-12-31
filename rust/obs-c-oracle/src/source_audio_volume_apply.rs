//! The test sources of oracle/source_audio_volume_apply.c: a zeroed
//! `struct obs_source` with its output buffers and its queue of audio actions,
//! and the original `obs_source_apply_audio_volume()`, renamed. Used by the
//! tests of the queue's owner (`obs-core`) and of the volume step
//! (`obs-source`). Sources cross as opaque pointers.

use core::ffi::{c_int, c_void};

/// `struct oracle_avap_fields`: the fields the step reads and writes; index 0
/// is push-to-mute, 1 push-to-talk.
#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub struct Fields {
    /// `audio_ts`.
    pub audio_ts: u64,
    /// The key delays.
    pub delay: [u64; 2],
    /// The key stop times.
    pub stop: [u64; 2],
    /// `audio_mixers`.
    pub audio_mixers: u32,
    /// `volume`.
    pub volume: f32,
    /// `enabled`.
    pub enabled: bool,
    /// `muted`.
    pub muted: bool,
    /// Whether each key is in use.
    pub key_enabled: [bool; 2],
    /// Whether each key is down.
    pub pressed: [bool; 2],
}

/// `struct oracle_avap_action`: `vol` for a volume and any unknown type, `set`
/// for the other three.
#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct CAction {
    /// `timestamp`.
    pub timestamp: u64,
    /// `type`.
    pub kind: c_int,
    /// `vol`.
    pub vol: f32,
    /// `set`.
    pub set: bool,
}

/// `AVAP_EVENTS`: the length of a [`Log`].
pub const EVENTS: usize = 64;

/// `struct oracle_avap_log`: what the mutexes of the calling thread saw.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct Log {
    /// How many entries are used.
    pub events: u32,
    /// 1 a lock, 2 an unlock, 3 either on another mutex.
    pub kind: [u32; EVENTS],
    /// The watched source's queue length at each.
    pub queue: [u64; EVENTS],
}

unsafe extern "C" {
    /// A new test source.
    pub fn oracle_avap_source_new() -> *mut c_void;
    /// Frees a test source.
    pub fn oracle_avap_source_free(source: *mut c_void);
    /// The samples of all output buffers of a source.
    pub fn oracle_avap_samples() -> usize;
    /// Sets the fields, the queue and every sample.
    pub fn oracle_avap_set(
        source: *mut c_void,
        fields: *const Fields,
        actions: *const CAction,
        num_actions: usize,
        samples: *const f32,
    );
    /// Reads them back, up to `cap` actions; returns the queue's length.
    pub fn oracle_avap_get(
        source: *const c_void,
        fields: *mut Fields,
        actions: *mut CAction,
        cap: usize,
        samples: *mut f32,
    ) -> usize;
    /// Starts an empty log of this source's mutex, or stops for NULL.
    pub fn oracle_avap_watch(source: *mut c_void);
    /// Copies the log.
    pub fn oracle_avap_log(out: *mut Log);
}
