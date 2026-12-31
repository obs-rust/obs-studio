//! `oracle_*` build of `shared/media-playback/media-playback/frame-pump.c.h`
//! (oracle/media_frame_pump.c), the original C frame pump of the media and
//! the preload cache's decode. It calls nothing but the host table it is
//! given, so a test passes it the same table as the Rust pump
//! (`obs-media-playback`'s `MpFrameHost` and `MpFrameDecodeHost`, whose
//! layout [`oracle_mp_frame_pump_layout`] checks).

use core::ffi::c_void;

unsafe extern "C" {
    /// `mp_frame_pump_prepare()`. `host` points to a `struct mp_frame_host`
    /// whose function pointers are all set.
    pub fn oracle_mp_frame_pump_prepare(host: *const c_void) -> bool;
    /// `mp_frame_pump_decode_all()`. `host` points to a `struct
    /// mp_frame_decode_host` whose function pointers are all set.
    pub fn oracle_mp_frame_pump_decode_all(host: *const c_void) -> bool;
    /// `mp_frame_pump_decoded_end()`.
    pub fn oracle_mp_frame_pump_decoded_end(video: FrameEnd, audio: FrameEnd) -> i64;
    /// The sizes and field offsets of `frame-pump.h`'s structs, as the C
    /// compiler lays them out (see oracle/media_frame_pump.c).
    pub fn oracle_mp_frame_pump_layout(out: *mut [usize; FRAME_PUMP_LAYOUT_LEN]);
}

/// `struct mp_frame_end`, as the C declares it.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FrameEnd {
    pub present: bool,
    /// In nanoseconds.
    pub timestamp: i64,
    pub duration: i64,
}

/// The length of [`oracle_mp_frame_pump_layout`]'s array.
pub const FRAME_PUMP_LAYOUT_LEN: usize = 43;
