//! The C ABI of `obs_output_get_video_conversion()`.
//!
//! The private output layout, the flag reads and their warnings, the stored
//! and scaled sizes, the video and its info, and every write to
//! `video_conversion` stay in C (`libobs/obs-output-get-video-conversion-fields.c.h`);
//! the safe core decides and orders them. The video's size and info come from
//! `obs-media-io`'s shims. The answer is the output's own field address, never
//! a copy; a NULL answer means no conversion.

use crate::video_conversion::{self as conversion, Host};
use core::ffi::{CStr, c_char, c_int, c_void};
use core::ptr;
use obs_media_io::ffi::video_io::{
    video_output_get_height, video_output_get_info, video_output_get_width,
};

unsafe extern "C" {
    fn obs_output_get_video_conversion_log_encoded(
        output: *const c_void,
        function: *const c_char,
    ) -> bool;
    fn obs_output_get_video_conversion_log_video(
        output: *const c_void,
        function: *const c_char,
    ) -> bool;
    fn obs_output_get_video_conversion_set(output: *const c_void) -> bool;
    fn obs_output_get_video_conversion_width(output: *const c_void) -> u32;
    fn obs_output_get_video_conversion_height(output: *const c_void) -> u32;
    fn obs_output_get_video_conversion_scaled_width(output: *const c_void) -> u32;
    fn obs_output_get_video_conversion_scaled_height(output: *const c_void) -> u32;
    fn obs_output_get_video_conversion_video(output: *const c_void) -> *mut c_void;
    fn obs_output_get_video_conversion_write_set(output: *mut c_void, width: u32, height: u32);
    fn obs_output_get_video_conversion_write_scaled(
        output: *mut c_void,
        format: c_int,
        colorspace: c_int,
        range: c_int,
        width: u32,
        height: u32,
    );
    fn obs_output_get_video_conversion_address(output: *mut c_void) -> *mut c_void;
}

/// The live output the core reads and writes through the C adapter.
struct Output(*mut c_void);

impl Host for Output {
    type Pointer = *mut c_void;

    fn log_flag_encoded(&mut self, function: &'static CStr) -> bool {
        // SAFETY: the caller keeps the output live; the name is static and
        // NUL terminated.
        unsafe { obs_output_get_video_conversion_log_encoded(self.0, function.as_ptr()) }
    }

    fn log_flag_video(&mut self, function: &'static CStr) -> bool {
        // SAFETY: as above.
        unsafe { obs_output_get_video_conversion_log_video(self.0, function.as_ptr()) }
    }

    fn set(&self) -> bool {
        // SAFETY: the caller keeps the output readable.
        unsafe { obs_output_get_video_conversion_set(self.0) }
    }

    fn set_size(&self) -> (u32, u32) {
        // SAFETY: as above; these read fields only.
        unsafe {
            (
                obs_output_get_video_conversion_width(self.0),
                obs_output_get_video_conversion_height(self.0),
            )
        }
    }

    fn scaled_size(&self) -> (u32, u32) {
        // SAFETY: as above.
        unsafe {
            (
                obs_output_get_video_conversion_scaled_width(self.0),
                obs_output_get_video_conversion_scaled_height(self.0),
            )
        }
    }

    fn video_size(&self) -> (u32, u32) {
        // SAFETY: the caller keeps the borrowed video live; both shims accept
        // NULL and answer 0.
        unsafe {
            let video = obs_output_get_video_conversion_video(self.0);
            (
                video_output_get_width(video),
                video_output_get_height(video),
            )
        }
    }

    fn video_format(&self) -> Option<c_int> {
        // SAFETY: the caller keeps the borrowed video live; the shim answers
        // NULL for no video, and a live info is immutable for its video.
        unsafe {
            let info = video_output_get_info(obs_output_get_video_conversion_video(self.0));
            if info.is_null() {
                None
            } else {
                Some((*info).format)
            }
        }
    }

    fn write_set(&mut self, width: u32, height: u32) {
        // SAFETY: the caller keeps the output writable.
        unsafe { obs_output_get_video_conversion_write_set(self.0, width, height) }
    }

    fn write_scaled(
        &mut self,
        format: c_int,
        colorspace: c_int,
        range: c_int,
        width: u32,
        height: u32,
    ) {
        // SAFETY: the caller keeps the output writable; the fields are C's own.
        unsafe {
            obs_output_get_video_conversion_write_scaled(
                self.0, format, colorspace, range, width, height,
            )
        }
    }

    fn conversion(&mut self) -> *mut c_void {
        // SAFETY: the caller keeps the output writable; the address is its own
        // `video_conversion` field.
        unsafe { obs_output_get_video_conversion_address(self.0) }
    }
}

/// The output's video conversion, or NULL when it has none. The pointer is the
/// output's own `video_conversion`, never a copy, and is valid as long as the
/// output is.
///
/// # Safety
///
/// `output` is a live output, as the C requires; its borrowed video must stay
/// live for the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_output_get_video_conversion(output: *mut c_void) -> *mut c_void {
    conversion::get_video_conversion(&mut Output(output), c"obs_output_get_video_conversion")
        .unwrap_or(ptr::null_mut())
}
