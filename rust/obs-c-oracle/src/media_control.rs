//! `oracle_*` build of `shared/media-playback/media-playback/control.c.h`
//! (oracle/media_control.c), the original C requests to the media thread.
//! Plain state on a caller's struct: no lock, no thread. The structs mirror
//! `control.h`; the action is a `u32` here, so any value the C returns can be
//! compared.

/// `struct mp_media_control`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct OracleControl {
    pub active: bool,
    pub stopping: bool,
    pub looping: bool,
    pub reconnecting: bool,
    pub pause: bool,
    pub reset: bool,
    pub kill: bool,
    pub preload_frame: bool,
    pub reset_ts: bool,
    pub seek: bool,
    pub seek_pos: i64,
}

/// `struct mp_control_turn`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct OracleTurn {
    pub action: u32,
    pub preload_frame: bool,
    pub pause: bool,
    pub seek_pos: i64,
}

/// `struct mp_control_reset`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct OracleReset {
    pub stopping: bool,
    pub active: bool,
}

unsafe extern "C" {
    pub fn oracle_mp_control_play(c: *mut OracleControl, looping: bool, reconnecting: bool);
    pub fn oracle_mp_control_stop(c: *mut OracleControl);
    pub fn oracle_mp_control_play_pause(c: *mut OracleControl, pause: bool);
    pub fn oracle_mp_control_seek(c: *mut OracleControl, pos_ms: i64);
    pub fn oracle_mp_control_preload_frame(c: *mut OracleControl);
    pub fn oracle_mp_control_kill(c: *mut OracleControl);
    pub fn oracle_mp_control_take(c: *mut OracleControl) -> OracleTurn;
    pub fn oracle_mp_control_begin_reset(c: *mut OracleControl) -> OracleReset;
    pub fn oracle_mp_control_stop_superseded(c: *const OracleControl) -> bool;
    pub fn oracle_mp_control_end(c: *mut OracleControl) -> bool;
    pub fn oracle_mp_control_interrupted(c: *const OracleControl) -> bool;
    /// The sizes and field offsets of `control.h`'s structs, as the C
    /// compiler lays them out (see oracle/media_control.c).
    pub fn oracle_mp_control_layout(out: *mut [usize; CONTROL_LAYOUT_LEN]);
}

/// The length of [`oracle_mp_control_layout`]'s array.
pub const CONTROL_LAYOUT_LEN: usize = 20;
