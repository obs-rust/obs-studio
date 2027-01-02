//! The functions of `media-playback/frame-format.h`, which `media.c.h` calls
//! in the hybrid build. Plain values in and out; see
//! [`crate::frame_format`]. The libobs enums are `u32`s.

use core::ffi::c_int;

use crate::frame_format::{self, ScaleSrc};

#[unsafe(no_mangle)]
pub extern "C" fn mp_format_video(av_format: c_int) -> u32 {
    frame_format::video_format(av_format)
}

#[unsafe(no_mangle)]
pub extern "C" fn mp_format_audio(av_format: c_int) -> u32 {
    frame_format::audio_format(av_format)
}

#[unsafe(no_mangle)]
pub extern "C" fn mp_format_speakers(channels: u8) -> u32 {
    frame_format::speakers(channels)
}

#[unsafe(no_mangle)]
pub extern "C" fn mp_format_color_space(
    av_space: c_int,
    av_trc: c_int,
    av_primaries: c_int,
) -> u32 {
    frame_format::color_space(av_space, av_trc, av_primaries)
}

#[unsafe(no_mangle)]
pub extern "C" fn mp_format_color_range(force_range: u32, av_range: c_int) -> u32 {
    frame_format::color_range(force_range, av_range)
}

#[unsafe(no_mangle)]
pub extern "C" fn mp_format_trc(av_trc: c_int) -> u32 {
    frame_format::trc(av_trc)
}

#[unsafe(no_mangle)]
pub extern "C" fn mp_format_flipped(linesize0: c_int, linesize1: c_int) -> bool {
    frame_format::flipped(linesize0, linesize1)
}

#[unsafe(no_mangle)]
pub extern "C" fn mp_format_audio_rate(sample_rate: c_int, speed: c_int) -> u32 {
    frame_format::audio_rate(sample_rate, speed)
}

#[unsafe(no_mangle)]
pub extern "C" fn mp_format_sws_colorspace(av_space: c_int) -> c_int {
    frame_format::sws_colorspace(av_space)
}

#[unsafe(no_mangle)]
pub extern "C" fn mp_format_sws_range(av_range: c_int) -> c_int {
    frame_format::sws_range(av_range)
}

/// `enum mp_format_scale` as a `u32` ([`frame_format::scale`]); `scaler` is
/// read only when `has_scaler`.
#[unsafe(no_mangle)]
pub extern "C" fn mp_format_scale(
    scale_format: c_int,
    frame: ScaleSrc,
    has_scaler: bool,
    scaler: ScaleSrc,
) -> u32 {
    frame_format::scale_action(scale_format, frame, has_scaler.then_some(scaler))
}
