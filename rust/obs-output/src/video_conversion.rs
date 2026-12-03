//! Safe core of `libobs/obs-output-get-video-conversion.c.h`:
//! `obs_output_get_video_conversion()`.
//!
//! The C function checks two flags first, each writing its warning under the
//! call's own name: an encoded output (with `inverse_log` set) refuses, then a
//! non-video output refuses. It then builds `struct obs_output_conversion_sizes`
//! from the stored `video_conversion`, the scaled size and the video's size,
//! and asks `obs_output_conversion_plan()` (the ported [`crate::video_checks`]
//! core). A set conversion gets its planned width and height; a scaled
//! conversion also copies the video's format with `VIDEO_CS_DEFAULT` and
//! `VIDEO_RANGE_DEFAULT`, but only when the output has a video: a scaled size
//! with no video has nothing to convert from, so it returns NULL (#2127). Any
//! other plan returns NULL. Every successful answer is the address of the
//! output's own `video_conversion`, never a copy; the other plans write
//! nothing.
//!
//! The flag reads, the warnings and every write stay in C: the shim reads them
//! through `libobs/obs-output-get-video-conversion-fields.c.h`, and
//! `video_output_get_width()`, `_height()` and `_info()` come from
//! `obs-media-io`. This core takes values and decides, in the C's order.

#![deny(
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::todo,
    clippy::unimplemented,
    clippy::unreachable
)]

use crate::video_checks::{self, Conversion, ConversionSizes};
use core::ffi::CStr;
use core::fmt::Debug;

/// `VIDEO_CS_DEFAULT` (`enum video_colorspace`, `media-io/video-io.h`).
pub const VIDEO_CS_DEFAULT: i32 = 0;
/// `VIDEO_RANGE_DEFAULT` (`enum video_range_type`, `media-io/video-io.h`).
pub const VIDEO_RANGE_DEFAULT: i32 = 0;

/// The output's private fields, read only where the C reads them, and the one
/// `video_conversion` field that the set and scaled plans write.
///
/// `Pointer` is the address of that same field, so a `Host` that returns it
/// proves the answer is the output's own storage, never a copy.
pub trait Host {
    /// The address of the output's `video_conversion`.
    type Pointer: Copy + Debug + PartialEq;

    /// `log_flag_encoded(output, function, true)`: read the encoded flag and
    /// write its warning when set, returning the flag.
    fn log_flag_encoded(&mut self, function: &'static CStr) -> bool;
    /// `log_flag_video(output, function)`: read the video flag and write its
    /// warning when clear, returning the flag.
    fn log_flag_video(&mut self, function: &'static CStr) -> bool;

    /// `video_conversion_set`.
    fn set(&self) -> bool;
    /// `video_conversion.width`, `video_conversion.height`.
    fn set_size(&self) -> (u32, u32);
    /// `scaled_width`, `scaled_height`.
    fn scaled_size(&self) -> (u32, u32);
    /// `video_output_get_width()`, `_height()` of the output's video (0, 0
    /// without one).
    fn video_size(&self) -> (u32, u32);
    /// `video_output_get_info(output->video)`: the video's format, or `None`
    /// without a video.
    fn video_format(&self) -> Option<i32>;

    /// Write the set plan's width and height; the format, colours and range
    /// stay as they were.
    fn write_set(&mut self, width: u32, height: u32);
    /// Write the whole scaled conversion: the video's format, the default
    /// colour space and range, and the planned size.
    fn write_scaled(&mut self, format: i32, colorspace: i32, range: i32, width: u32, height: u32);

    /// The address of the output's `video_conversion`, after any write.
    fn conversion(&mut self) -> Self::Pointer;
}

/// `obs_output_get_video_conversion()`: NULL after either flag warning, else
/// the plan's answer. The set plan writes its width and height and a scaled
/// plan writes the whole conversion when the video has info; a scaled plan
/// without a video writes nothing. A plan of none writes nothing. Every
/// success is the output's own `video_conversion` address.
pub fn get_video_conversion<H: Host>(host: &mut H, function: &'static CStr) -> Option<H::Pointer> {
    if host.log_flag_encoded(function) || !host.log_flag_video(function) {
        return None;
    }

    let set = host.set();
    let (set_width, set_height) = host.set_size();
    let (scaled_width, scaled_height) = host.scaled_size();
    let (video_width, video_height) = host.video_size();
    let sizes = ConversionSizes {
        set,
        set_width,
        set_height,
        scaled_width,
        scaled_height,
        video_width,
        video_height,
    };

    match video_checks::video_conversion(&sizes) {
        Conversion::None => None,
        Conversion::UseSet { width, height } => {
            host.write_set(width, height);
            Some(host.conversion())
        }
        Conversion::Scaled { width, height } => {
            let format = host.video_format()?;
            host.write_scaled(format, VIDEO_CS_DEFAULT, VIDEO_RANGE_DEFAULT, width, height);
            Some(host.conversion())
        }
    }
}
