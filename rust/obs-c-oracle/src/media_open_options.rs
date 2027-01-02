//! `oracle_*` build of `shared/media-playback/media-playback/open-options.c.h`
//! (oracle/media_open_options.c), the original C of what the media thread
//! asks of FFmpeg when it opens and seeks. Pure functions of their
//! arguments. The structs mirror `open-options.h`.

use core::ffi::{c_char, c_int};

/// `struct mp_open_options`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct OracleOpenOptions {
    pub buffer_size: bool,
    pub no_buffer: bool,
    pub live_probe: bool,
    pub network: bool,
}

/// `struct mp_seek_plan`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct OracleSeekPlan {
    pub backward: bool,
    pub exact: bool,
}

unsafe extern "C" {
    pub fn oracle_mp_open_options(
        path: *const c_char,
        is_local_file: bool,
        buffering: c_int,
    ) -> OracleOpenOptions;
    pub fn oracle_mp_open_is_rtsp(path: *const c_char) -> bool;
    pub fn oracle_mp_seek_plan(has_duration: bool, exact: bool) -> OracleSeekPlan;
    /// The sizes and field offsets of `open-options.h`'s structs, as the C
    /// compiler lays them out (see oracle/media_open_options.c).
    pub fn oracle_mp_open_options_layout(out: *mut [usize; OPEN_OPTIONS_LAYOUT_LEN]);
}

/// The length of [`oracle_mp_open_options_layout`]'s array.
pub const OPEN_OPTIONS_LAYOUT_LEN: usize = 8;
