//! `oracle_*` build of `shared/media-playback/media-playback/media-glue.c.h`
//! (oracle/media_media_glue.c), the original C order of the media's FFmpeg
//! glue. It calls the host table it is given and the original C clock and
//! scaler decision, so a test passes it the same table as the Rust build
//! (`obs-media-playback`'s `MpPacketHost`, `MpScaleHost`, `MpMeasureHost`
//! and `MpInterruptHost`, whose layout [`oracle_mp_media_glue_layout`]
//! checks).

use core::ffi::c_void;

unsafe extern "C" {
    /// `mp_glue_next_packet()`. `host` points to a `struct mp_packet_host`
    /// whose function pointers are all set.
    pub fn oracle_mp_glue_next_packet(host: *const c_void) -> i32;
    /// `mp_glue_check_scaling()`. `host` points to a `struct mp_scale_host`
    /// whose function pointers are all set.
    pub fn oracle_mp_glue_check_scaling(host: *const c_void) -> bool;
    /// `mp_glue_measure_duration()`. `host` points to a
    /// `struct mp_measure_host` whose function pointers are all set.
    pub fn oracle_mp_glue_measure_duration(host: *const c_void);
    /// `mp_glue_interrupt()`. `host` points to a `struct mp_interrupt_host`
    /// whose function pointers are all set.
    pub fn oracle_mp_glue_interrupt(host: *const c_void) -> i32;
    /// The sizes and field offsets of `media-glue.h`'s structs, as the C
    /// compiler lays them out (see oracle/media_media_glue.c).
    pub fn oracle_mp_media_glue_layout(out: *mut [usize; MEDIA_GLUE_LAYOUT_LEN]);
}

/// The length of [`oracle_mp_media_glue_layout`]'s array.
pub const MEDIA_GLUE_LAYOUT_LEN: usize = 67;
