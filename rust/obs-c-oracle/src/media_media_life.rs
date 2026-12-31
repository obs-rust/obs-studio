//! `oracle_*` build of `shared/media-playback/media-playback/media-life.c.h`
//! (oracle/media_media_life.c), the original C order of the media's public
//! lifecycle. It calls the host table it is given and the original C clock,
//! so a test passes it the same table as the Rust build
//! (`obs-media-playback`'s `MpLifeHost`, whose layout
//! [`oracle_mp_media_life_layout`] checks). Its structs by value are passed
//! as the mirrors below, which have the C layout (the same check).

use core::ffi::c_void;

/// `struct mp_life_options`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct OracleLifeOptions {
    pub is_local_file: bool,
    pub full_decode: bool,
    pub measure_duration: bool,
    pub speed: i32,
}

/// `struct mp_life_settings`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct OracleLifeSettings {
    pub speed: i32,
    pub measure_duration: bool,
}

/// `struct mp_life_command`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct OracleLifeCommand {
    pub kind: i32,
    pub looping: bool,
    pub reconnecting: bool,
    pub pause: bool,
    pub pos: i64,
}

unsafe extern "C" {
    /// `mp_life_normalize()`.
    pub fn oracle_mp_life_normalize(options: OracleLifeOptions) -> OracleLifeSettings;
    /// `mp_life_init()`. `host` points to a `struct mp_life_host` whose
    /// function pointers are all set; so for each below.
    pub fn oracle_mp_life_init(host: *const c_void) -> bool;
    /// `mp_life_free()`.
    pub fn oracle_mp_life_free(host: *const c_void);
    /// `mp_life_command()`.
    pub fn oracle_mp_life_command(host: *const c_void, command: OracleLifeCommand);
    /// `mp_life_preload_frame()`.
    pub fn oracle_mp_life_preload_frame(host: *const c_void);
    /// `mp_life_current_time()`.
    pub fn oracle_mp_life_current_time(host: *const c_void) -> i64;
    /// `mp_life_duration()`.
    pub fn oracle_mp_life_duration(host: *const c_void) -> i64;
    /// `mp_life_frames()`.
    pub fn oracle_mp_life_frames(host: *const c_void) -> i64;
    /// The sizes and field offsets of `media-life.h`'s structs, as the C
    /// compiler lays them out (see oracle/media_media_life.c).
    pub fn oracle_mp_media_life_layout(out: *mut [usize; MEDIA_LIFE_LAYOUT_LEN]);
}

/// The length of [`oracle_mp_media_life_layout`]'s array.
pub const MEDIA_LIFE_LAYOUT_LEN: usize = 65;
