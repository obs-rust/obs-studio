//! C ABI for `libobs/obs-source-async-texture-size.c.h`:
//! `set_async_texture_size()`, which `async_tick()`, the deinterlace
//! update, `obs_source_set_video_frame_internal()` and
//! `obs_source_show_preloaded_video()` run to decide whether an async frame
//! needs new textures, and rebuild them, with its `init_gpu_conversion()`
//! step. `obs-internal.h` declares it without `EXPORT`, so the shim stays
//! hidden (`rust-hidden.d`).
//!
//! Runs the safe core ([`crate::async_texture_size`]) over the C-owned
//! source and frame: the fields, the frame, the graphics context,
//! `convert_video_format()`, `deinterlacing_enabled()`,
//! `set_deinterlace_texture_size()` and every graphics call are one access
//! each through the adapters of `obs-source-async-texture-size-fields.c.h`.
//! Like the C, nothing checks the source or the frame: the callers pass live
//! ones. The texture and texrender pointers cross as they are.
//!
//! Intentional difference from C: a channel count above `MAX_AV_PLANES`
//! (never stored: the plan has at most four) stops the texture loop at the
//! last slot, where the C would write past the source's arrays.

use core::ffi::{c_int, c_void};
use core::ptr::{self, NonNull};
use core::sync::atomic::{AtomicU32, Ordering};

use crate::async_texture_size::{self, Host};

/// Stores a new async frame size. `obs_source_get_width()` and
/// `obs_source_get_height()` load it on other threads
/// (`source_base_size::async_size()`) while the graphics thread stores it
/// here, so both sides are atomic at the field's address (#8140).
///
/// # Safety
/// `field` is the `async_width` or `async_height` of a live source.
unsafe fn store_size(field: *mut u32, value: u32) {
    // SAFETY: the caller's contract; a uint32_t field has the size and
    // alignment of an AtomicU32.
    unsafe { AtomicU32::from_ptr(field).store(value, Ordering::SeqCst) }
}

unsafe extern "C" {
    fn obs_source_async_texture_size_frame_width(frame: *const c_void) -> u32;
    fn obs_source_async_texture_size_frame_height(frame: *const c_void) -> u32;
    fn obs_source_async_texture_size_frame_format(frame: *const c_void) -> c_int;
    fn obs_source_async_texture_size_frame_full_range(frame: *const c_void) -> bool;
    fn obs_source_async_texture_size_frame_trc(frame: *const c_void) -> u8;
    fn obs_source_async_texture_size_width(source: *const c_void) -> u32;
    fn obs_source_async_texture_size_height(source: *const c_void) -> u32;
    fn obs_source_async_texture_size_format(source: *const c_void) -> c_int;
    fn obs_source_async_texture_size_full_range(source: *const c_void) -> bool;
    fn obs_source_async_texture_size_trc(source: *const c_void) -> u8;
    fn obs_source_async_texture_size_width_field(source: *mut c_void) -> *mut u32;
    fn obs_source_async_texture_size_height_field(source: *mut c_void) -> *mut u32;
    fn obs_source_async_texture_size_set_format(source: *mut c_void, format: c_int);
    fn obs_source_async_texture_size_set_full_range(source: *mut c_void, full_range: bool);
    fn obs_source_async_texture_size_set_trc(source: *mut c_void, trc: u8);
    fn obs_source_async_texture_size_enter_context();
    fn obs_source_async_texture_size_leave_context();
    fn obs_source_async_texture_size_texture(source: *const c_void, plane: usize) -> *mut c_void;
    fn obs_source_async_texture_size_set_texture(
        source: *mut c_void,
        plane: usize,
        tex: *mut c_void,
    );
    fn obs_source_async_texture_size_prev_texture(
        source: *const c_void,
        plane: usize,
    ) -> *mut c_void;
    fn obs_source_async_texture_size_set_prev_texture(
        source: *mut c_void,
        plane: usize,
        tex: *mut c_void,
    );
    fn obs_source_async_texture_size_texture_destroy(tex: *mut c_void);
    fn obs_source_async_texture_size_texrender(source: *const c_void) -> *mut c_void;
    fn obs_source_async_texture_size_prev_texrender(source: *const c_void) -> *mut c_void;
    fn obs_source_async_texture_size_set_texrender(source: *mut c_void, texrender: *mut c_void);
    fn obs_source_async_texture_size_set_prev_texrender(
        source: *mut c_void,
        texrender: *mut c_void,
    );
    fn obs_source_async_texture_size_texrender_destroy(texrender: *mut c_void);
    fn obs_source_async_texture_size_convert_video_format(format: c_int, trc: u8) -> c_int;
    fn obs_source_async_texture_size_set_convert_width(
        source: *mut c_void,
        channel: usize,
        width: u32,
    );
    fn obs_source_async_texture_size_set_convert_height(
        source: *mut c_void,
        channel: usize,
        height: u32,
    );
    fn obs_source_async_texture_size_set_texture_format(
        source: *mut c_void,
        channel: usize,
        format: c_int,
    );
    fn obs_source_async_texture_size_set_channel_count(source: *mut c_void, count: c_int);
    fn obs_source_async_texture_size_channel_count(source: *const c_void) -> c_int;
    fn obs_source_async_texture_size_convert_width(source: *const c_void, channel: usize) -> u32;
    fn obs_source_async_texture_size_convert_height(source: *const c_void, channel: usize) -> u32;
    fn obs_source_async_texture_size_texture_format(source: *const c_void, channel: usize)
    -> c_int;
    fn obs_source_async_texture_size_set_gpu_conversion(source: *mut c_void, gpu_conversion: bool);
    fn obs_source_async_texture_size_texrender_create(
        format: c_int,
        zsformat: c_int,
    ) -> *mut c_void;
    fn obs_source_async_texture_size_texture_create(
        width: u32,
        height: u32,
        format: c_int,
        levels: u32,
        flags: u32,
    ) -> *mut c_void;
    fn obs_source_async_texture_size_deinterlacing_enabled(source: *const c_void) -> bool;
    fn obs_source_async_texture_size_deinterlace_texture_size(source: *mut c_void);
}

/// The caller's live source.
#[derive(Clone, Copy)]
struct Source(*mut c_void);

/// The caller's live frame.
#[derive(Clone, Copy)]
struct Frame(*const c_void);

/// A non-null `gs_texture_t *`.
#[derive(Clone, Copy)]
struct Texture(NonNull<c_void>);

/// A non-null `gs_texrender_t *`.
#[derive(Clone, Copy)]
struct Texrender(NonNull<c_void>);

fn texture_ptr(tex: Option<Texture>) -> *mut c_void {
    tex.map_or(ptr::null_mut(), |t| t.0.as_ptr())
}

fn texrender_ptr(texrender: Option<Texrender>) -> *mut c_void {
    texrender.map_or(ptr::null_mut(), |t| t.0.as_ptr())
}

/// The live libobs source and frame the caller hands over.
struct Libobs;

// SAFETY (every method): `source` and `frame` are the caller's live,
// non-null source and frame; the core passes planes and channels below
// MAX_AV_PLANES, and the textures and texrenders the adapters gave.
impl Host for Libobs {
    type Source = Source;
    type Frame = Frame;
    type Texture = Texture;
    type Texrender = Texrender;
    fn frame_width(&self, frame: Frame) -> u32 {
        // SAFETY: a live frame.
        unsafe { obs_source_async_texture_size_frame_width(frame.0) }
    }
    fn frame_height(&self, frame: Frame) -> u32 {
        // SAFETY: a live frame.
        unsafe { obs_source_async_texture_size_frame_height(frame.0) }
    }
    fn frame_format(&self, frame: Frame) -> i32 {
        // SAFETY: a live frame.
        unsafe { obs_source_async_texture_size_frame_format(frame.0) }
    }
    fn frame_full_range(&self, frame: Frame) -> bool {
        // SAFETY: a live frame.
        unsafe { obs_source_async_texture_size_frame_full_range(frame.0) }
    }
    fn frame_trc(&self, frame: Frame) -> u8 {
        // SAFETY: a live frame.
        unsafe { obs_source_async_texture_size_frame_trc(frame.0) }
    }
    fn async_width(&self, source: Source) -> u32 {
        // SAFETY: a live source.
        unsafe { obs_source_async_texture_size_width(source.0) }
    }
    fn async_height(&self, source: Source) -> u32 {
        // SAFETY: a live source.
        unsafe { obs_source_async_texture_size_height(source.0) }
    }
    fn async_format(&self, source: Source) -> i32 {
        // SAFETY: a live source.
        unsafe { obs_source_async_texture_size_format(source.0) }
    }
    fn async_full_range(&self, source: Source) -> bool {
        // SAFETY: a live source.
        unsafe { obs_source_async_texture_size_full_range(source.0) }
    }
    fn async_trc(&self, source: Source) -> u8 {
        // SAFETY: a live source.
        unsafe { obs_source_async_texture_size_trc(source.0) }
    }
    fn set_async_width(&self, source: Source, width: u32) {
        // SAFETY: a live source; its async_width field.
        unsafe { store_size(obs_source_async_texture_size_width_field(source.0), width) }
    }
    fn set_async_height(&self, source: Source, height: u32) {
        // SAFETY: a live source; its async_height field.
        unsafe { store_size(obs_source_async_texture_size_height_field(source.0), height) }
    }
    fn set_async_format(&self, source: Source, format: i32) {
        // SAFETY: a live source; the frame's own format.
        unsafe { obs_source_async_texture_size_set_format(source.0, format) }
    }
    fn set_async_full_range(&self, source: Source, full_range: bool) {
        // SAFETY: a live source.
        unsafe { obs_source_async_texture_size_set_full_range(source.0, full_range) }
    }
    fn set_async_trc(&self, source: Source, trc: u8) {
        // SAFETY: a live source.
        unsafe { obs_source_async_texture_size_set_trc(source.0, trc) }
    }
    fn enter_context(&self) {
        // SAFETY: libobs is up while a source ticks.
        unsafe { obs_source_async_texture_size_enter_context() }
    }
    fn texture(&self, source: Source, plane: usize) -> Option<Texture> {
        // SAFETY: a live source and a plane below MAX_AV_PLANES.
        NonNull::new(unsafe { obs_source_async_texture_size_texture(source.0, plane) }).map(Texture)
    }
    fn set_texture(&self, source: Source, plane: usize, tex: Option<Texture>) {
        // SAFETY: a live source, a plane below MAX_AV_PLANES and a texture
        // the adapters gave, or NULL.
        unsafe { obs_source_async_texture_size_set_texture(source.0, plane, texture_ptr(tex)) }
    }
    fn prev_texture(&self, source: Source, plane: usize) -> Option<Texture> {
        // SAFETY: a live source and a plane below MAX_AV_PLANES.
        NonNull::new(unsafe { obs_source_async_texture_size_prev_texture(source.0, plane) })
            .map(Texture)
    }
    fn set_prev_texture(&self, source: Source, plane: usize, tex: Option<Texture>) {
        // SAFETY: as for set_texture.
        unsafe { obs_source_async_texture_size_set_prev_texture(source.0, plane, texture_ptr(tex)) }
    }
    fn texture_destroy(&self, tex: Option<Texture>) {
        // SAFETY: a texture of the source's, or NULL, in the context.
        unsafe { obs_source_async_texture_size_texture_destroy(texture_ptr(tex)) }
    }
    fn texrender(&self, source: Source) -> Option<Texrender> {
        // SAFETY: a live source.
        NonNull::new(unsafe { obs_source_async_texture_size_texrender(source.0) }).map(Texrender)
    }
    fn prev_texrender(&self, source: Source) -> Option<Texrender> {
        // SAFETY: a live source.
        NonNull::new(unsafe { obs_source_async_texture_size_prev_texrender(source.0) })
            .map(Texrender)
    }
    fn set_texrender(&self, source: Source, texrender: Option<Texrender>) {
        // SAFETY: a live source and a texrender the adapters gave, or NULL.
        unsafe { obs_source_async_texture_size_set_texrender(source.0, texrender_ptr(texrender)) }
    }
    fn set_prev_texrender(&self, source: Source, texrender: Option<Texrender>) {
        // SAFETY: as for set_texrender.
        unsafe {
            obs_source_async_texture_size_set_prev_texrender(source.0, texrender_ptr(texrender));
        }
    }
    fn texrender_destroy(&self, texrender: Option<Texrender>) {
        // SAFETY: a texrender of the source's, or NULL, in the context.
        unsafe { obs_source_async_texture_size_texrender_destroy(texrender_ptr(texrender)) }
    }
    fn convert_video_format(&self, format: i32, trc: u8) -> i32 {
        // SAFETY: no pointers.
        unsafe { obs_source_async_texture_size_convert_video_format(format, trc) }
    }
    fn set_async_convert_width(&self, source: Source, channel: usize, width: u32) {
        // SAFETY: a live source and a channel below the plan's four.
        unsafe { obs_source_async_texture_size_set_convert_width(source.0, channel, width) }
    }
    fn set_async_convert_height(&self, source: Source, channel: usize, height: u32) {
        // SAFETY: as for set_async_convert_width.
        unsafe { obs_source_async_texture_size_set_convert_height(source.0, channel, height) }
    }
    fn set_async_texture_format(&self, source: Source, channel: usize, format: i32) {
        // SAFETY: as for set_async_convert_width; the plan's format.
        unsafe { obs_source_async_texture_size_set_texture_format(source.0, channel, format) }
    }
    fn set_async_channel_count(&self, source: Source, count: i32) {
        // SAFETY: a live source.
        unsafe { obs_source_async_texture_size_set_channel_count(source.0, count) }
    }
    fn async_channel_count(&self, source: Source) -> i32 {
        // SAFETY: a live source.
        unsafe { obs_source_async_texture_size_channel_count(source.0) }
    }
    fn async_convert_width(&self, source: Source, channel: usize) -> u32 {
        // SAFETY: a live source and a channel below MAX_AV_PLANES.
        unsafe { obs_source_async_texture_size_convert_width(source.0, channel) }
    }
    fn async_convert_height(&self, source: Source, channel: usize) -> u32 {
        // SAFETY: as for async_convert_width.
        unsafe { obs_source_async_texture_size_convert_height(source.0, channel) }
    }
    fn async_texture_format(&self, source: Source, channel: usize) -> i32 {
        // SAFETY: as for async_convert_width.
        unsafe { obs_source_async_texture_size_texture_format(source.0, channel) }
    }
    fn set_async_gpu_conversion(&self, source: Source, gpu_conversion: bool) {
        // SAFETY: a live source.
        unsafe { obs_source_async_texture_size_set_gpu_conversion(source.0, gpu_conversion) }
    }
    fn texrender_create(&self, format: i32, zsformat: i32) -> Option<Texrender> {
        // SAFETY: in the context; a gs_color_format and GS_ZS_NONE.
        NonNull::new(unsafe { obs_source_async_texture_size_texrender_create(format, zsformat) })
            .map(Texrender)
    }
    fn texture_create(
        &self,
        width: u32,
        height: u32,
        format: i32,
        levels: u32,
        flags: u32,
    ) -> Option<Texture> {
        // SAFETY: in the context; no data.
        NonNull::new(unsafe {
            obs_source_async_texture_size_texture_create(width, height, format, levels, flags)
        })
        .map(Texture)
    }
    fn deinterlacing_enabled(&self, source: Source) -> bool {
        // SAFETY: a live source.
        unsafe { obs_source_async_texture_size_deinterlacing_enabled(source.0) }
    }
    fn set_deinterlace_texture_size(&self, source: Source) {
        // SAFETY: a live source, in the context.
        unsafe { obs_source_async_texture_size_deinterlace_texture_size(source.0) }
    }
    fn leave_context(&self) {
        // SAFETY: after the core's enter.
        unsafe { obs_source_async_texture_size_leave_context() }
    }
}

/// `set_async_texture_size(source, frame)`.
///
/// # Safety
/// `source` and `frame` are a live async source and frame; libobs is up.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn set_async_texture_size(source: *mut c_void, frame: *const c_void) -> bool {
    async_texture_size::set_async_texture_size(&Libobs, Source(source), Frame(frame))
}
