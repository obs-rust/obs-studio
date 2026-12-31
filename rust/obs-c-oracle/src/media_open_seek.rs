//! `oracle_*` build of `shared/media-playback/media-playback/open-seek.c.h`
//! (oracle/media_open_seek.c), the original C open and seek of the media. It
//! calls the host table it is given and the original C seek plan, so a test
//! passes it the same table as the Rust build (`obs-media-playback`'s
//! `MpOpenHost` and `MpSeekHost`, whose layout [`oracle_mp_open_seek_layout`]
//! checks).

use core::ffi::c_void;

unsafe extern "C" {
    /// `mp_open_seek_open()`. `host` points to a `struct mp_open_host` whose
    /// function pointers are all set.
    pub fn oracle_mp_open_seek_open(host: *const c_void) -> bool;
    /// `mp_open_seek_seek()`. `host` points to a `struct mp_seek_host` whose
    /// function pointers are all set.
    pub fn oracle_mp_open_seek_seek(host: *const c_void, pos: i64, exact: bool);
    /// The sizes and field offsets of `open-seek.h`'s structs, as the C
    /// compiler lays them out (see oracle/media_open_seek.c).
    pub fn oracle_mp_open_seek_layout(out: *mut [usize; OPEN_SEEK_LAYOUT_LEN]);
}

/// The length of [`oracle_mp_open_seek_layout`]'s array.
pub const OPEN_SEEK_LAYOUT_LEN: usize = 48;
