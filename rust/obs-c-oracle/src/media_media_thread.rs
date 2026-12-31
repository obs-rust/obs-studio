//! `oracle_*` build of `shared/media-playback/media-playback/media-thread.c.h`
//! (oracle/media_media_thread.c), the original C loop of the media thread. It
//! calls nothing but the `struct mp_media_host` it is given, so a test passes
//! it the same table as the Rust loop (`obs-media-playback`'s `MpMediaHost`,
//! whose layout [`oracle_mp_media_thread_layout`] checks).

use core::ffi::c_void;

unsafe extern "C" {
    /// `mp_media_thread_run()`. `host` points to a `struct mp_media_host`
    /// whose function pointers are all set.
    pub fn oracle_mp_media_thread_run(host: *const c_void) -> bool;
    /// `mp_media_thread_reset()`, with the same table.
    pub fn oracle_mp_media_thread_reset(host: *const c_void) -> bool;
    /// `mp_media_thread_eof()`, with the same table.
    pub fn oracle_mp_media_thread_eof(host: *const c_void) -> bool;
    /// The sizes and field offsets of `media-thread.h`'s structs, as the C
    /// compiler lays them out (see oracle/media_media_thread.c).
    pub fn oracle_mp_media_thread_layout(out: *mut [usize; MEDIA_THREAD_LAYOUT_LEN]);
}

/// The length of [`oracle_mp_media_thread_layout`]'s array.
pub const MEDIA_THREAD_LAYOUT_LEN: usize = 39;
