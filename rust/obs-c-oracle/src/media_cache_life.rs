//! `oracle_*` build of `shared/media-playback/media-playback/cache-life.c.h`
//! (oracle/media_cache_life.c), the original C order of the preload cache's
//! public lifecycle and send glue. It calls nothing but the host table it is
//! given, so a test passes it the same table as the Rust build
//! (`obs-media-playback`'s `MpCacheLifeHost`, whose layout
//! [`oracle_mp_cache_life_layout`] checks). Its structs by value are passed
//! as the mirrors below, which have the C layout (the same check).

use core::ffi::c_void;

/// `struct mp_life_command`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct OracleCacheCommand {
    pub kind: i32,
    pub looping: bool,
    pub reconnecting: bool,
    pub pause: bool,
    pub pos: i64,
}

/// `MP_CACHE_AUDIO_PLANES`.
pub const ORACLE_AUDIO_PLANES: usize = 8;

/// `struct mp_cache_audio_layout`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct OracleAudioLayout {
    pub planes: usize,
    pub offset: [usize; ORACLE_AUDIO_PLANES],
    pub size: [usize; ORACLE_AUDIO_PLANES],
}

unsafe extern "C" {
    /// `mp_cache_life_init()`. `host` points to a
    /// `struct mp_cache_life_host` whose function pointers are all set; so
    /// for each below.
    pub fn oracle_mp_cache_life_init(host: *const c_void) -> bool;
    /// `mp_cache_life_free()`.
    pub fn oracle_mp_cache_life_free(host: *const c_void);
    /// `mp_cache_life_command()`.
    pub fn oracle_mp_cache_life_command(host: *const c_void, command: OracleCacheCommand);
    /// `mp_cache_life_preload_frame()`.
    pub fn oracle_mp_cache_life_preload_frame(host: *const c_void);
    /// `mp_cache_life_current_time()`.
    pub fn oracle_mp_cache_life_current_time(host: *const c_void) -> i64;
    /// `mp_cache_life_frames()`.
    pub fn oracle_mp_cache_life_frames(host: *const c_void) -> i64;
    /// `mp_cache_life_duration()`.
    pub fn oracle_mp_cache_life_duration(host: *const c_void) -> i64;
    /// `mp_cache_life_send_video()`.
    pub fn oracle_mp_cache_life_send_video(host: *const c_void, preload: bool);
    /// `mp_cache_life_send_audio()`.
    pub fn oracle_mp_cache_life_send_audio(host: *const c_void);
    /// `mp_cache_life_seek_to()`.
    pub fn oracle_mp_cache_life_seek_to(host: *const c_void, pos: i64);
    /// `mp_cache_life_audio_layout()`; reads nothing but its arguments.
    pub fn oracle_mp_cache_life_audio_layout(
        planes: usize,
        total: usize,
        bytes_per_channel: usize,
        frames: u32,
    ) -> OracleAudioLayout;
    /// The sizes and field offsets of `cache-life.h`'s structs, as the C
    /// compiler lays them out (see oracle/media_cache_life.c).
    pub fn oracle_mp_cache_life_layout(out: *mut [usize; CACHE_LIFE_LAYOUT_LEN]);
}

/// The length of [`oracle_mp_cache_life_layout`]'s array.
pub const CACHE_LIFE_LAYOUT_LEN: usize = 65;
