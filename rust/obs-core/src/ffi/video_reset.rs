//! `obs_reset_video()` (#6469) over the private adapters of
//! `libobs/obs-video-reset-fields.c.h`: the core pointer, its video state,
//! the five video steps of `obs.c.h` and the `core_video_release` signal stay
//! C. The decisions are the safe core's ([`crate::video_reset`]); the two log
//! lines go to `blog()` with the original's format strings, so the text is
//! byte-identical.
//!
//! The freed-mix and unbound-encoder arrays `collect_mix_videos()` and
//! `unbind_encoders()` hand out are the host's between the calls;
//! `repoint_outputs()`, `rebind_encoders()` and `release_freed_videos()` free
//! them, as the C function's locals did.

use core::ffi::{CStr, c_char, c_int, c_void};
use core::ptr;
use std::ffi::CString;

use crate::ffi::canvas_video_info_getter::VideoInfo;
use crate::video_reset::{Host, Info, Line, Yuv, reset_video};

/// `LOG_INFO` (`util/base.h`).
pub const LOG_INFO: c_int = 300;

/// The separator's format.
pub const SEPARATOR_FORMAT: &CStr = c"---------------------------------";

/// The settings block's format, the original's.
pub const SETTINGS_FORMAT: &CStr = c"video settings reset:\n\tbase resolution:   %dx%d\n\toutput resolution: %dx%d\n\tdownscale filter:  %s\n\tfps:               %d/%d\n\tformat:            %s\n\tYUV mode:          %s%s%s";

unsafe extern "C" {
    fn blog(level: c_int, format: *const c_char, ...);

    fn obs_video_reset_core() -> bool;
    fn obs_video_reset_lock();
    fn obs_video_reset_unlock();
    fn obs_video_reset_graphics_present() -> bool;
    fn obs_video_reset_init_graphics(ovi: *mut c_void) -> c_int;
    fn obs_video_reset_free_graphics();
    fn obs_video_reset_init_video(ovi: *mut c_void) -> c_int;
    fn obs_video_reset_stop_video();
    fn obs_video_reset_free_video();
    fn obs_video_reset_signal_core_video_release();

    fn obs_video_active() -> bool;
    fn outputs_starting() -> bool;
    fn obs_video_output_size_valid(width: u32, height: u32) -> bool;
    fn obs_video_size_valid(width: u32, height: u32) -> bool;

    fn collect_mix_videos(out: *mut *mut c_void, out_num: *mut usize);
    fn unbind_encoders(
        freed: *const c_void,
        num: usize,
        out: *mut *mut c_void,
        out_num: *mut usize,
    );
    fn repoint_outputs(freed: *mut c_void, num: usize);
    fn rebind_encoders(unbound: *mut c_void, num: usize);
    fn release_freed_videos(freed: *mut c_void, num: usize);

    fn obs_free_canvas_mixes();
    fn source_profiler_reset_video(ovi: *const c_void);
}

/// The `struct obs_video_info` the caller owns, read once and written back
/// after the alignment, and the arrays carried across the reset.
struct Core {
    ovi: *mut c_void,
    freed: *mut c_void,
    num_freed: usize,
    unbound: *mut c_void,
    num_unbound: usize,
}

// SAFETY: each method is one step of the C original through its private
// adapter or the function of that name; the caller's `ovi` is live for the
// whole reset, and the arrays are the host's own.
impl Host for Core {
    fn core_present(&mut self) -> bool {
        // SAFETY: the core pointer's own test.
        unsafe { obs_video_reset_core() }
    }

    fn lock_reset(&mut self) {
        // SAFETY: called after `core_present()` answered true, and the mutex
        // lives as long as the core.
        unsafe { obs_video_reset_lock() };
    }

    fn unlock_reset(&mut self) {
        // SAFETY: this thread took the mutex in `lock_reset()`.
        unsafe { obs_video_reset_unlock() };
    }

    fn video_active(&mut self) -> bool {
        // SAFETY: in a reset the core is initialized and no lock it takes is
        // held by this thread.
        unsafe { obs_video_active() }
    }

    fn outputs_starting(&mut self) -> bool {
        // SAFETY: as `video_active()`, and the walk takes the output list's
        // lock itself.
        unsafe { outputs_starting() }
    }

    fn output_size_valid(&mut self, width: u32, height: u32) -> bool {
        // SAFETY: no pointers.
        unsafe { obs_video_output_size_valid(width, height) }
    }

    fn base_size_valid(&mut self, width: u32, height: u32) -> bool {
        // SAFETY: no pointers.
        unsafe { obs_video_size_valid(width, height) }
    }

    fn collect_mix_videos(&mut self) {
        // SAFETY: the two out-parameters are the host's own writable fields.
        unsafe { collect_mix_videos(&mut self.freed, &mut self.num_freed) };
    }

    fn signal_core_video_release(&mut self) {
        // SAFETY: the core's own signal handler; the parameters are the C's
        // zeroed calldata, made in C.
        unsafe { obs_video_reset_signal_core_video_release() };
    }

    fn unbind_encoders(&mut self) {
        // SAFETY: the array `collect_mix_videos()` handed out, live until
        // `release_freed_videos()`; the two out-parameters are writable.
        unsafe {
            unbind_encoders(
                self.freed,
                self.num_freed,
                &mut self.unbound,
                &mut self.num_unbound,
            );
        }
    }

    fn stop_video(&mut self) {
        // SAFETY: a reset holds no video lock.
        unsafe { obs_video_reset_stop_video() };
    }

    fn free_canvas_mixes(&mut self) {
        // SAFETY: a reset holds no canvas lock; the mix list is the core's.
        unsafe { obs_free_canvas_mixes() };
    }

    fn free_video(&mut self) {
        // SAFETY: the video was stopped just before.
        unsafe { obs_video_reset_free_video() };
    }

    fn repoint_outputs(&mut self) {
        // SAFETY: the array is live until `release_freed_videos()`.
        unsafe { repoint_outputs(self.freed, self.num_freed) };
    }

    fn rebind_encoders(&mut self) {
        // SAFETY: the array `unbind_encoders()` handed out; it is freed here.
        unsafe { rebind_encoders(self.unbound, self.num_unbound) };
        self.unbound = ptr::null_mut();
        self.num_unbound = 0;
    }

    fn release_freed_videos(&mut self) {
        // SAFETY: the array is live until here; it is freed here.
        unsafe { release_freed_videos(self.freed, self.num_freed) };
        self.freed = ptr::null_mut();
        self.num_freed = 0;
    }

    fn set_output_size(&mut self, width: u32, height: u32) {
        // SAFETY: the caller's `ovi`, live for the whole reset.
        let info = unsafe { &mut *self.ovi.cast::<VideoInfo>() };
        info.output_width = width;
        info.output_height = height;
    }

    fn graphics_present(&mut self) -> bool {
        // SAFETY: reads only the nullness of the core's graphics field.
        unsafe { obs_video_reset_graphics_present() }
    }

    fn init_graphics(&mut self) -> i32 {
        // SAFETY: the caller's `ovi`, aligned and live.
        unsafe { obs_video_reset_init_graphics(self.ovi) }
    }

    fn free_graphics(&mut self) {
        // SAFETY: the graphics device `init_graphics()` left behind, or none.
        unsafe { obs_video_reset_free_graphics() };
    }

    fn log(&mut self, line: Line) {
        match line {
            // SAFETY: a format with no conversions.
            Line::Separator => unsafe { blog(LOG_INFO, SEPARATOR_FORMAT.as_ptr()) },
            Line::Settings {
                base_width,
                base_height,
                output_width,
                output_height,
                scale_type,
                fps_num,
                fps_den,
                format,
                yuv,
            } => {
                let scale_type = c_string(scale_type);
                let format = c_string(format);
                let (colorspace, slash, range) = yuv_names(yuv);
                // SAFETY: five `%d`, then a NUL-terminated string for each
                // `%s`, in the format's order.
                unsafe {
                    blog(
                        LOG_INFO,
                        SETTINGS_FORMAT.as_ptr(),
                        base_width,
                        base_height,
                        output_width,
                        output_height,
                        scale_type.as_ptr(),
                        fps_num,
                        fps_den,
                        format.as_ptr(),
                        colorspace.as_ptr(),
                        slash.as_ptr(),
                        range.as_ptr(),
                    );
                }
            }
        }
    }

    fn profiler_reset_video(&mut self) {
        // SAFETY: the caller's `ovi`, live and with a nonzero `fps_den`: the
        // reset refused a zero interval before this step.
        unsafe { source_profiler_reset_video(self.ovi) };
    }

    fn init_video(&mut self) -> i32 {
        // SAFETY: the caller's `ovi`, live for the whole reset.
        unsafe { obs_video_reset_init_video(self.ovi) }
    }
}

/// The whole YUV mode: the colours and range names, or `None` and the two
/// empty strings the original's conditional `%s` arguments give.
fn yuv_names(yuv: Option<Yuv>) -> (CString, &'static CStr, CString) {
    match yuv {
        Some(Yuv { colorspace, range }) => (c_string(colorspace), c"/", c_string(range)),
        None => (c"None".to_owned(), c"", c"".to_owned()),
    }
}

/// A `&'static str` from the C's own name tables. Those hold no NUL byte, so
/// the copy ends where the string does.
fn c_string(text: &'static str) -> CString {
    CString::new(text).unwrap_or_default()
}

/// The info the reset reads from the caller's `struct obs_video_info`.
///
/// # Safety
/// `ovi` is the caller's live, readable `struct obs_video_info`.
unsafe fn info_from_c(ovi: *const c_void) -> Info {
    // SAFETY: the caller's readable struct.
    let ovi = unsafe { &*ovi.cast::<VideoInfo>() };
    Info {
        fps_num: ovi.fps_num,
        fps_den: ovi.fps_den,
        base_width: ovi.base_width,
        base_height: ovi.base_height,
        output_width: ovi.output_width,
        output_height: ovi.output_height,
        output_format: ovi.output_format,
        output_colorspace: ovi.colorspace,
        range: ovi.range,
        scale_type: ovi.scale_type,
    }
}

/// `obs_reset_video()`: the gates, the reset and the re-pointing of the mixes.
///
/// # Safety
/// `ovi` is read only once every gate passed, exactly as the original read it
/// at its output-size gate, so it must be a live, writable
/// `struct obs_video_info` unless a gate refuses first; the caller holds no
/// lock the reset's locks are ordered behind.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_reset_video(ovi: *mut c_void) -> c_int {
    let mut core = Core {
        ovi,
        freed: ptr::null_mut(),
        num_freed: 0,
        unbound: ptr::null_mut(),
        num_unbound: 0,
    };
    // SAFETY: read only after the gates passed, as the original's output-size
    // gate read the caller's struct and not before.
    reset_video(&mut core, || unsafe { info_from_c(ovi) })
}
