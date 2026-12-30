//! C ABI of `obs_source_video_render()` (`obs.h`, `EXPORT`, in
//! `libobs/cmake/rust-exports.d`), with its `source_render_video()`,
//! `source_draw_route()` and `get_type_format()` steps.
//!
//! Runs the safe core ([`crate::video_render`]) over the C-owned source:
//! the validity check, the reference, every field read, the skip, the two
//! async updates, the five draws and the debug marker are one access each
//! through the adapters of `obs-source-video-render-fields.c.h`. The filter
//! chain and the filter target draw through this export again.
//!
//! No intentional differences from C.

use core::ffi::{CStr, c_char, c_int, c_void};
use core::ptr::{self, NonNull};

use crate::video_render::{self, Host};

unsafe extern "C" {
    fn obs_source_video_render_valid(source: *const c_void) -> bool;
    fn obs_source_video_render_get_ref(source: *mut c_void) -> *mut c_void;
    fn obs_source_video_render_release(source: *mut c_void);
    fn obs_source_video_render_type(source: *const c_void) -> c_int;
    fn obs_source_video_render_flags(source: *const c_void) -> u32;
    fn obs_source_video_render_has_filter_parent(source: *const c_void) -> bool;
    fn obs_source_video_render_skip(source: *mut c_void);
    fn obs_source_video_render_rendering_filter(source: *const c_void) -> bool;
    fn obs_source_video_render_deinterlacing(source: *const c_void) -> bool;
    fn obs_source_video_render_deinterlace_update(source: *mut c_void);
    fn obs_source_video_render_update_async(source: *mut c_void);
    fn obs_source_video_render_has_data(source: *const c_void) -> bool;
    fn obs_source_video_render_enabled(source: *const c_void) -> bool;
    fn obs_source_video_render_has_filters(source: *const c_void) -> bool;
    fn obs_source_video_render_has_video_render(source: *const c_void) -> bool;
    fn obs_source_video_render_filter_target(source: *const c_void) -> *mut c_void;
    fn obs_source_video_render_filter_target_ref(source: *mut c_void) -> *mut c_void;
    fn obs_source_video_render_draw_filters(source: *mut c_void);
    fn obs_source_video_render_draw_main(source: *mut c_void);
    fn obs_source_video_render_draw_deinterlace(source: *mut c_void);
    fn obs_source_video_render_draw_async(source: *mut c_void);
    fn obs_source_video_render_marker_begin(format: *const c_char, source: *mut c_void);
    fn obs_source_video_render_marker_end();
}

/// A non-NULL source as the C passes it; only the adapters dereference it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Source(NonNull<c_void>);

impl Source {
    /// A non-NULL C source.
    pub fn from_raw(ptr: NonNull<c_void>) -> Self {
        Self(ptr)
    }

    /// The C source.
    pub fn as_raw(self) -> NonNull<c_void> {
        self.0
    }

    fn new(ptr: *mut c_void) -> Option<Self> {
        NonNull::new(ptr).map(Self)
    }

    fn ptr(self) -> *mut c_void {
        self.0.as_ptr()
    }
}

fn raw(source: Option<Source>) -> *mut c_void {
    source.map_or(ptr::null_mut(), Source::ptr)
}

/// libobs.
#[derive(Clone, Copy, Debug, Default)]
pub struct Libobs;

// SAFETY (every method): `source` is the caller's source (NULL only for the
// validity check), live while the core holds its reference, rendered in the
// graphics context.
impl Host for Libobs {
    type Source = Source;

    fn valid(&self, source: Option<Source>) -> bool {
        // SAFETY: NULL or the caller's source; the check reads nothing else.
        unsafe { obs_source_video_render_valid(raw(source)) }
    }
    fn get_ref(&self, source: Source) -> Option<Source> {
        // SAFETY: the caller's live source.
        Source::new(unsafe { obs_source_video_render_get_ref(source.ptr()) })
    }
    fn release(&self, source: Source) {
        // SAFETY: the reference get_ref() took.
        unsafe { obs_source_video_render_release(source.ptr()) }
    }
    fn source_type(&self, source: Source) -> i32 {
        // SAFETY: a live source.
        unsafe { obs_source_video_render_type(source.ptr()) }
    }
    fn output_flags(&self, source: Source) -> u32 {
        // SAFETY: a live source.
        unsafe { obs_source_video_render_flags(source.ptr()) }
    }
    fn has_filter_parent(&self, source: Source) -> bool {
        // SAFETY: a live source.
        unsafe { obs_source_video_render_has_filter_parent(source.ptr()) }
    }
    fn skip_video_filter(&self, source: Source) {
        // SAFETY: a live filter, in the graphics context.
        unsafe { obs_source_video_render_skip(source.ptr()) }
    }
    fn rendering_filter(&self, source: Source) -> bool {
        // SAFETY: a live source.
        unsafe { obs_source_video_render_rendering_filter(source.ptr()) }
    }
    fn deinterlacing(&self, source: Source) -> bool {
        // SAFETY: a live source.
        unsafe { obs_source_video_render_deinterlacing(source.ptr()) }
    }
    fn deinterlace_update_async_video(&self, source: Source) {
        // SAFETY: a live async source, in the graphics context.
        unsafe { obs_source_video_render_deinterlace_update(source.ptr()) }
    }
    fn update_async_video(&self, source: Source) {
        // SAFETY: a live async source, in the graphics context.
        unsafe { obs_source_video_render_update_async(source.ptr()) }
    }
    fn has_data(&self, source: Source) -> bool {
        // SAFETY: a live source.
        unsafe { obs_source_video_render_has_data(source.ptr()) }
    }
    fn enabled(&self, source: Source) -> bool {
        // SAFETY: a live source.
        unsafe { obs_source_video_render_enabled(source.ptr()) }
    }
    fn has_filters(&self, source: Source) -> bool {
        // SAFETY: a live source.
        unsafe { obs_source_video_render_has_filters(source.ptr()) }
    }
    fn has_video_render(&self, source: Source) -> bool {
        // SAFETY: a live source.
        unsafe { obs_source_video_render_has_video_render(source.ptr()) }
    }
    fn filter_target(&self, source: Source) -> Option<Source> {
        // SAFETY: a live source.
        Source::new(unsafe { obs_source_video_render_filter_target(source.ptr()) })
    }
    fn filter_target_ref(&self, source: Source) -> Option<Source> {
        // SAFETY: a live filter, whose parent is live too.
        Source::new(unsafe { obs_source_video_render_filter_target_ref(source.ptr()) })
    }
    fn render_filters(&self, source: Source) {
        // SAFETY: a live source with filters, in the graphics context.
        unsafe { obs_source_video_render_draw_filters(source.ptr()) }
    }
    fn main_render(&self, source: Source) {
        // SAFETY: a live source, in the graphics context.
        unsafe { obs_source_video_render_draw_main(source.ptr()) }
    }
    fn deinterlace_render(&self, source: Source) {
        // SAFETY: a live source, in the graphics context.
        unsafe { obs_source_video_render_draw_deinterlace(source.ptr()) }
    }
    fn render_async_video(&self, source: Source) {
        // SAFETY: a live source, in the graphics context.
        unsafe { obs_source_video_render_draw_async(source.ptr()) }
    }
    fn marker_begin(&self, format: &'static CStr, source: Source) {
        // SAFETY: a static NUL-terminated format and a live source.
        unsafe { obs_source_video_render_marker_begin(format.as_ptr(), source.ptr()) }
    }
    fn marker_end(&self) {
        // SAFETY: after marker_begin(), in the graphics context.
        unsafe { obs_source_video_render_marker_end() }
    }
}

/// `obs_source_video_render(source)`.
///
/// # Safety
/// `source` is NULL or a live source, called where the original may be
/// (inside the graphics context).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_source_video_render(source: *mut c_void) {
    video_render::video_render(&Libobs, Source::new(source));
}
