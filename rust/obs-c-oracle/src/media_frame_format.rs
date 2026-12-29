//! `oracle_*` build of `shared/media-playback/media-playback/frame-format.c.h`
//! (oracle/media_frame_format.c), the original C frame description of the
//! media thread. Pure functions: no state, no lock. The libobs enums they
//! return are `u32`s here.

use core::ffi::c_int;

unsafe extern "C" {
    pub fn oracle_mp_format_video(av_format: c_int) -> u32;
    pub fn oracle_mp_format_audio(av_format: c_int) -> u32;
    pub fn oracle_mp_format_speakers(channels: u8) -> u32;
    pub fn oracle_mp_format_color_space(av_space: c_int, av_trc: c_int, av_primaries: c_int)
    -> u32;
    pub fn oracle_mp_format_color_range(force_range: u32, av_range: c_int) -> u32;
    pub fn oracle_mp_format_trc(av_trc: c_int) -> u32;
    pub fn oracle_mp_format_flipped(linesize0: c_int, linesize1: c_int) -> bool;
    pub fn oracle_mp_format_audio_rate(sample_rate: c_int, speed: c_int) -> u32;
}
