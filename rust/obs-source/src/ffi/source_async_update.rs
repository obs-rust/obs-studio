//! C ABI for `libobs/obs-source-async-update.c.h`:
//! `obs_source_update_async_video()`, which `source_render_video()` runs
//! once per render for an async source before it draws, with its
//! `check_to_swap_bgrx_bgra()` and `recreate_async_texture()` steps.
//! `obs-source.c.h` declares it without `EXPORT`, so the shim stays hidden
//! (`rust-hidden.d`).
//!
//! Runs the safe core ([`crate::async_update`]) over the C-owned source:
//! the fields, `audio_buf_mutex`, the first texture, the frame's fields,
//! the canvas frame time and the calls (`obs_source_get_frame()`,
//! `obs_source_release_frame()`, `set_async_texture_size()`,
//! `update_async_textures()`) are one access
//! each through the adapters of `obs-source-async-update-fields.c.h`. Like
//! the C, nothing checks the source: `source_render_video()` passes a live
//! one, inside the graphics context. Frame pointers cross as they are.
//!
//! No intentional differences from C but the one of
//! [`crate::async_update`], which both builds have (#7690).

use core::ffi::{c_int, c_void};
use core::ptr::NonNull;

use super::async_frames::{self, AsyncFrames};
use crate::async_update::{self, Host};

unsafe extern "C" {
    fn obs_source_async_update_rendered(source: *const c_void) -> bool;
    fn obs_source_async_update_set_rendered(source: *mut c_void, rendered: bool);
    fn obs_source_async_update_get_frame(source: *mut c_void) -> *mut c_void;
    fn obs_source_async_update_release_frame(source: *mut c_void, frame: *mut c_void);
    fn obs_source_async_update_texture_format(source: *const c_void) -> c_int;
    fn obs_source_async_update_texture_width(source: *const c_void) -> u32;
    fn obs_source_async_update_texture_height(source: *const c_void) -> u32;
    fn obs_source_async_update_destroy_texture(source: *mut c_void);
    fn obs_source_async_update_create_texture(source: *mut c_void, cx: u32, cy: u32, format: c_int);
    fn obs_source_async_update_frame_format(frame: *const c_void) -> c_int;
    fn obs_source_async_update_timestamp(frame: *const c_void) -> u64;
    fn obs_source_async_update_decoupled(source: *const c_void) -> bool;
    fn obs_source_async_update_unbuffered(source: *const c_void) -> bool;
    fn obs_source_async_update_lock_audio(source: *mut c_void);
    fn obs_source_async_update_unlock_audio(source: *mut c_void);
    fn obs_source_async_update_frame_time() -> u64;
    fn obs_source_async_update_set_timing_adjust(source: *mut c_void, adjust: u64);
    fn obs_source_async_update_set_timing_set(source: *mut c_void, set: bool);
    fn obs_source_async_update_update_texture(source: *const c_void) -> bool;
    fn obs_source_async_update_set_update_texture(source: *mut c_void, update: bool);
    fn obs_source_async_update_fit_textures(source: *mut c_void, frame: *const c_void) -> bool;
    fn obs_source_async_update_upload(source: *mut c_void, frame: *const c_void);
    fn obs_source_async_update_set_stale(source: *mut c_void, stale: bool);
    fn obs_source_async_update_set_last_rendered_ts(source: *mut c_void, ts: u64);
}

/// The caller's live source.
#[derive(Clone, Copy)]
struct Source(*mut c_void);

/// The non-null frame `obs_source_get_frame()` returned.
#[derive(Clone, Copy)]
struct Frame(NonNull<c_void>);

/// The live libobs source the caller hands over.
struct Libobs;

// SAFETY (every method): `source` is the caller's live, non-null source,
// rendered in the graphics context, and a frame the one
// `obs_source_get_frame()` returned for it, as the core calls them.
impl Host for Libobs {
    type Source = Source;
    type Frame = Frame;
    type Guard<'a> = Option<AsyncFrames>;
    fn lock_async(&self, source: Source) -> Option<AsyncFrames> {
        // SAFETY: a live source, never NULL.
        unsafe { async_frames::Source::new(source.0) }.map(AsyncFrames::lock)
    }
    fn async_rendered(&self, source: Source) -> bool {
        // SAFETY: a live source.
        unsafe { obs_source_async_update_rendered(source.0) }
    }
    fn set_async_rendered(&self, source: Source, rendered: bool) {
        // SAFETY: a live source.
        unsafe { obs_source_async_update_set_rendered(source.0, rendered) }
    }
    fn get_frame(&self, source: Source) -> Option<Frame> {
        // SAFETY: a live source.
        NonNull::new(unsafe { obs_source_async_update_get_frame(source.0) }).map(Frame)
    }
    fn release_frame(&self, source: Source, frame: Frame) {
        // SAFETY: a live source and the frame it gave out.
        unsafe { obs_source_async_update_release_frame(source.0, frame.0.as_ptr()) }
    }
    fn texture_color_format(&self, source: Source) -> i32 {
        // SAFETY: a live source, in the graphics context.
        unsafe { obs_source_async_update_texture_format(source.0) }
    }
    fn texture_width(&self, source: Source) -> u32 {
        // SAFETY: a live source, in the graphics context.
        unsafe { obs_source_async_update_texture_width(source.0) }
    }
    fn texture_height(&self, source: Source) -> u32 {
        // SAFETY: a live source, in the graphics context.
        unsafe { obs_source_async_update_texture_height(source.0) }
    }
    fn destroy_texture(&self, source: Source) {
        // SAFETY: a live source, in the graphics context; the core creates
        // the replacement next.
        unsafe { obs_source_async_update_destroy_texture(source.0) }
    }
    fn create_texture(&self, source: Source, cx: u32, cy: u32, format: i32) {
        // SAFETY: a live source, in the graphics context.
        unsafe { obs_source_async_update_create_texture(source.0, cx, cy, format) }
    }
    fn frame_format(&self, frame: Frame) -> i32 {
        // SAFETY: the frame the source gave out.
        unsafe { obs_source_async_update_frame_format(frame.0.as_ptr()) }
    }
    fn timestamp(&self, frame: Frame) -> u64 {
        // SAFETY: the frame the source gave out.
        unsafe { obs_source_async_update_timestamp(frame.0.as_ptr()) }
    }
    fn async_decoupled(&self, source: Source) -> bool {
        // SAFETY: a live source.
        unsafe { obs_source_async_update_decoupled(source.0) }
    }
    fn async_unbuffered(&self, source: Source) -> bool {
        // SAFETY: a live source.
        unsafe { obs_source_async_update_unbuffered(source.0) }
    }
    fn lock_audio(&self, source: Source) {
        // SAFETY: a live source.
        unsafe { obs_source_async_update_lock_audio(source.0) }
    }
    fn unlock_audio(&self, source: Source) {
        // SAFETY: a live source whose audio_buf_mutex this thread holds.
        unsafe { obs_source_async_update_unlock_audio(source.0) }
    }
    fn frame_time(&self) -> u64 {
        // SAFETY: libobs is up while a source renders.
        unsafe { obs_source_async_update_frame_time() }
    }
    fn set_timing_adjust(&self, source: Source, adjust: u64) {
        // SAFETY: a live source whose audio_buf_mutex this thread holds.
        unsafe { obs_source_async_update_set_timing_adjust(source.0, adjust) }
    }
    fn set_timing_set(&self, source: Source, set: bool) {
        // SAFETY: a live source whose audio_buf_mutex this thread holds.
        unsafe { obs_source_async_update_set_timing_set(source.0, set) }
    }
    fn async_update_texture(&self, source: Source) -> bool {
        // SAFETY: a live source.
        unsafe { obs_source_async_update_update_texture(source.0) }
    }
    fn set_async_update_texture(&self, source: Source, update: bool) {
        // SAFETY: a live source.
        unsafe { obs_source_async_update_set_update_texture(source.0, update) }
    }
    fn fit_textures(&self, source: Source, frame: Frame) -> bool {
        // SAFETY: a live source, in the graphics context, and its frame.
        unsafe { obs_source_async_update_fit_textures(source.0, frame.0.as_ptr()) }
    }
    fn update_async_textures(&self, source: Source, frame: Frame) {
        // SAFETY: a live source, in the graphics context, and its frame.
        unsafe { obs_source_async_update_upload(source.0, frame.0.as_ptr()) }
    }
    fn set_async_textures_stale(&self, source: Source, stale: bool) {
        // SAFETY: a live source.
        unsafe { obs_source_async_update_set_stale(source.0, stale) }
    }
    fn set_async_last_rendered_ts(&self, source: Source, ts: u64) {
        // SAFETY: a live source.
        unsafe { obs_source_async_update_set_last_rendered_ts(source.0, ts) }
    }
}

/// `obs_source_update_async_video(source)`.
///
/// # Safety
/// `source` is a live async source, rendered in the graphics context.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_source_update_async_video(source: *mut c_void) {
    async_update::update_async_video(&Libobs, Source(source));
}
