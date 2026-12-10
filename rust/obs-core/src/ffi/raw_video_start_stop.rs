//! `start_raw_video()` / `stop_raw_video()` (#6420). When the mix's
//! `raw_active` count moves is the safe core's
//! ([`crate::raw_video_start_stop`]); the mix lookup is obs-core's own
//! `get_mix_for_video()`, the connection obs-media-io's
//! `video_output_connect2()` / `video_output_disconnect2()`, and the count
//! the private adapters of `libobs/obs-raw-video-start-stop-fields.c.h`,
//! each named through [`RawVideoCalls`] so the Tier 3 probe can run the same
//! shim body over recording stand-ins.
use core::ffi::c_void;
use core::ptr::NonNull;

pub use obs_media_io::ffi::video_io::video_output_callback_t as Callback;
pub use obs_media_io::ffi::video_io::video_scale_info as Conversion;

use crate::raw_video_start_stop::{RawVideo, start, stop};

/// `struct obs_core_video_mix`, opaque here.
pub type Mix = c_void;
/// `video_t`, opaque here.
pub type Video = c_void;

unsafe extern "C" {
    fn obs_raw_video_raw_active_inc(mix: *mut Mix);
    fn obs_raw_video_raw_active_dec(mix: *mut Mix);
}

/// The calls `start_raw_video()` and `stop_raw_video()` make.
pub trait RawVideoCalls {
    /// `get_mix_for_video(video)`.
    ///
    /// # Safety
    /// As for `get_mix_for_video()`: an initialized core.
    unsafe fn get_mix(&mut self, video: *mut Video) -> *mut Mix;
    /// `video_output_connect2(video, conversion, frame_rate_divisor,
    /// callback, param)`.
    ///
    /// # Safety
    /// The caller's arguments, as `video_output_connect2()` requires them.
    unsafe fn connect(
        &mut self,
        video: *mut Video,
        conversion: *const Conversion,
        frame_rate_divisor: u32,
        callback: Callback,
        param: *mut c_void,
    ) -> bool;
    /// `video_output_disconnect2(video, callback, param)`.
    ///
    /// # Safety
    /// The caller's arguments, as `video_output_disconnect2()` requires them.
    unsafe fn disconnect(
        &mut self,
        video: *mut Video,
        callback: Callback,
        param: *mut c_void,
    ) -> bool;
    /// `os_atomic_inc_long(&mix->raw_active)`.
    ///
    /// # Safety
    /// `mix` is what [`RawVideoCalls::get_mix`] returned, not NULL.
    unsafe fn raise(&mut self, mix: *mut Mix);
    /// `os_atomic_dec_long(&mix->raw_active)`.
    ///
    /// # Safety
    /// As for [`RawVideoCalls::raise`].
    unsafe fn lower(&mut self, mix: *mut Mix);
}

/// The production calls.
struct Libobs;

impl RawVideoCalls for Libobs {
    unsafe fn get_mix(&mut self, video: *mut Video) -> *mut Mix {
        // SAFETY: the caller's contract: an initialized core.
        unsafe { super::get_mix_for_video::get_mix_for_video(video) }
    }
    unsafe fn connect(
        &mut self,
        video: *mut Video,
        conversion: *const Conversion,
        frame_rate_divisor: u32,
        callback: Callback,
        param: *mut c_void,
    ) -> bool {
        // SAFETY: the caller's arguments, passed through unchanged.
        unsafe {
            obs_media_io::ffi::video_io::video_output_connect2(
                video,
                conversion,
                frame_rate_divisor,
                callback,
                param,
            )
        }
    }
    unsafe fn disconnect(
        &mut self,
        video: *mut Video,
        callback: Callback,
        param: *mut c_void,
    ) -> bool {
        // SAFETY: the caller's arguments, passed through unchanged.
        unsafe { obs_media_io::ffi::video_io::video_output_disconnect2(video, callback, param) }
    }
    unsafe fn raise(&mut self, mix: *mut Mix) {
        // SAFETY: a listed, live mix.
        unsafe { obs_raw_video_raw_active_inc(mix) }
    }
    unsafe fn lower(&mut self, mix: *mut Mix) {
        // SAFETY: a listed, live mix.
        unsafe { obs_raw_video_raw_active_dec(mix) }
    }
}

/// One call's arguments and calls.
struct Call<'a, C> {
    calls: &'a mut C,
    video: *mut Video,
    conversion: *const Conversion,
    frame_rate_divisor: u32,
    callback: Callback,
    param: *mut c_void,
}

impl<C: RawVideoCalls> RawVideo for Call<'_, C> {
    type Mix = NonNull<Mix>;
    fn mix(&mut self) -> Option<NonNull<Mix>> {
        // SAFETY: the caller's video, under the caller's contract.
        NonNull::new(unsafe { self.calls.get_mix(self.video) })
    }
    fn connect(&mut self) -> bool {
        // SAFETY: the caller's arguments, unchanged.
        unsafe {
            self.calls.connect(
                self.video,
                self.conversion,
                self.frame_rate_divisor,
                self.callback,
                self.param,
            )
        }
    }
    fn disconnect(&mut self) -> bool {
        // SAFETY: the caller's arguments, unchanged.
        unsafe { self.calls.disconnect(self.video, self.callback, self.param) }
    }
    fn raise(&mut self, mix: &NonNull<Mix>) {
        // SAFETY: the mix the lookup returned, not NULL.
        unsafe { self.calls.raise(mix.as_ptr()) }
    }
    fn lower(&mut self, mix: &NonNull<Mix>) {
        // SAFETY: as in `raise`.
        unsafe { self.calls.lower(mix.as_ptr()) }
    }
}

/// `start_raw_video()` over the given calls.
///
/// # Safety
/// The arguments are what the calls accept, as for the C function.
pub unsafe fn start_raw_video_with<C: RawVideoCalls>(
    calls: &mut C,
    video: *mut Video,
    conversion: *const Conversion,
    frame_rate_divisor: u32,
    callback: Callback,
    param: *mut c_void,
) {
    start(&mut Call {
        calls,
        video,
        conversion,
        frame_rate_divisor,
        callback,
        param,
    });
}

/// `stop_raw_video()` over the given calls.
///
/// # Safety
/// The arguments are what the calls accept, as for the C function.
pub unsafe fn stop_raw_video_with<C: RawVideoCalls>(
    calls: &mut C,
    video: *mut Video,
    callback: Callback,
    param: *mut c_void,
) {
    stop(&mut Call {
        calls,
        video,
        conversion: core::ptr::null(),
        frame_rate_divisor: 0,
        callback,
        param,
    });
}

/// # Safety
/// As for the C function: an initialized core, and `video`, `conversion`,
/// `callback` and `param` as `video_output_connect2()` accepts them.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn start_raw_video(
    video: *mut Video,
    conversion: *const Conversion,
    frame_rate_divisor: u32,
    callback: Callback,
    param: *mut c_void,
) {
    // SAFETY: the caller's contract, passed through.
    unsafe {
        start_raw_video_with(
            &mut Libobs,
            video,
            conversion,
            frame_rate_divisor,
            callback,
            param,
        );
    }
}

/// # Safety
/// As for the C function: an initialized core, and `video`, `callback` and
/// `param` as `video_output_disconnect2()` accepts them.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn stop_raw_video(video: *mut Video, callback: Callback, param: *mut c_void) {
    // SAFETY: the caller's contract, passed through.
    unsafe { stop_raw_video_with(&mut Libobs, video, callback, param) }
}
