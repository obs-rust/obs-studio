//! C ABI for `libobs/obs-source-get-release-frame.c.h`:
//! `obs_source_get_frame()` and `obs_source_release_frame()` (`EXPORT` in
//! `obs.h`, `rust-exports.d`), and `remove_async_frame()`, declared in
//! `obs-internal.h` without `EXPORT` (`rust-hidden.d`).
//!
//! Runs the safe core ([`crate::get_release_frame`]) over
//! [`super::async_frames`], the owner of `cur_async_frame`, the cache and
//! `async_mutex`. The frame crosses as a [`HeldFrame`]: taken out by
//! `obs_source_get_frame()`, given back by `obs_source_release_frame()`. A
//! NULL source logs the `obs_source_valid()` line.
//!
//! No intentional differences from C.

use core::ffi::{CStr, c_char, c_int, c_void};
use core::ptr::null_mut;

use super::async_frames::{AsyncFrames, Frame, HeldFrame, Source};
use crate::async_tick::Slot;
use crate::get_release_frame::{self, Host};

unsafe extern "C" {
    fn blog(level: c_int, format: *const c_char, ...);
}

/// `LOG_DEBUG` (`util/base.h`).
const LOG_DEBUG: c_int = 400;

/// The live libobs objects the caller hands over.
#[derive(Debug, Clone, Copy)]
pub struct Libobs;

impl Host for Libobs {
    type Source = Source;
    type Frame = Frame;
    type Guard<'a> = AsyncFrames;
    fn null_source(&self, func: &'static CStr) {
        // SAFETY: static strings match the two %s arguments of the format.
        unsafe {
            blog(
                LOG_DEBUG,
                c"%s: Null '%s' parameter".as_ptr(),
                func.as_ptr(),
                c"source".as_ptr(),
            );
        }
    }
    fn lock(&self, source: Source) -> AsyncFrames {
        AsyncFrames::lock(source)
    }
    fn take_current(&self, frames: &AsyncFrames) -> Option<Frame> {
        let current = frames.frame(Slot::Cur);
        frames.set_frame(Slot::Cur, None);
        current
    }
    fn addref(&self, frame: Frame) {
        frame.add_ref();
    }
    fn release_ref(&self, frame: Frame) -> bool {
        // SAFETY: `Host::release_ref`: the reference the caller of
        // `obs_source_release_frame()` gives back (or a dropped `HeldFrame`).
        unsafe { frame.drop_ref() == 0 }
    }
    fn destroy(&self, frame: Frame) {
        // SAFETY: `Host::destroy`: `release_ref()` left 0, so the cache let
        // go of the frame before; or a frame without a source, which the
        // caller of `obs_source_release_frame()` gives up.
        unsafe { frame.destroy() }
    }
    fn return_to_cache(&self, frames: &AsyncFrames, frame: Frame) {
        frames.recycle(frame);
    }
}

/// `obs_source_get_frame(source)`.
///
/// # Safety
/// `source` is NULL or a live source.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_source_get_frame(source: *mut c_void) -> *mut c_void {
    // SAFETY: NULL or the caller's live source.
    match unsafe { Source::new(source) } {
        Some(source) => HeldFrame::take(source).map_or(null_mut(), HeldFrame::into_raw),
        None => {
            Libobs.null_source(c"obs_source_get_frame");
            null_mut()
        }
    }
}

/// `obs_source_release_frame(source, frame)`.
///
/// # Safety
/// `source` is NULL or a live source; `frame` is NULL or a live frame the
/// caller holds a reference to (or owns, with a NULL source).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_source_release_frame(source: *mut c_void, frame: *mut c_void) {
    // SAFETY: NULL or the caller's live source and frame.
    let (source, frame) = unsafe { (Source::new(source), Frame::new(frame)) };
    match (source, frame) {
        // SAFETY: the caller gives up the reference it holds.
        (Some(source), Some(frame)) => drop(unsafe { HeldFrame::from_raw(source, frame) }),
        (source, frame) => get_release_frame::release_frame(&Libobs, source, frame),
    }
}

/// `remove_async_frame(source, frame)`: the frame's cache entry is free
/// again.
///
/// # Safety
/// `source` is a live source whose `async_mutex` this thread holds; `frame`
/// is NULL or a live frame.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn remove_async_frame(source: *mut c_void, frame: *mut c_void) {
    // SAFETY: the caller's live source, whose mutex the caller holds, and
    // NULL or its live frame. No cache entry holds NULL, so NULL is nothing
    // to do.
    unsafe {
        if let (Some(source), Some(frame)) = (Source::new(source), Frame::new(frame)) {
            AsyncFrames::held(source).recycle(frame);
        }
    }
}
