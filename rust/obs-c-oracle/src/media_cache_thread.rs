//! `oracle_*` build of `shared/media-playback/media-playback/cache-thread.c.h`
//! (oracle/media_cache_thread.c), the original C loop of the preload cache's
//! thread. It calls nothing but the `struct mp_cache_host` it is given, so a
//! test passes it the same table as the Rust loop (`obs-media-playback`'s
//! `MpCacheHost`, whose layout [`oracle_mp_cache_thread_layout`] checks).

use core::ffi::c_void;

unsafe extern "C" {
    /// `mp_cache_thread_run()`. `host` points to a `struct mp_cache_host`
    /// whose function pointers are all set.
    pub fn oracle_mp_cache_thread_run(host: *const c_void) -> bool;
    /// The sizes and field offsets of `cache-thread.h`'s structs, as the C
    /// compiler lays them out (see oracle/media_cache_thread.c).
    pub fn oracle_mp_cache_thread_layout(out: *mut [usize; CACHE_THREAD_LAYOUT_LEN]);
}

/// The length of [`oracle_mp_cache_thread_layout`]'s array.
pub const CACHE_THREAD_LAYOUT_LEN: usize = 36;
