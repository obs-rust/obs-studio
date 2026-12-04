//! C ABI for `libobs/obs-source-video-render-draws.c.h`:
//! `obs_source_render_filters()` and `obs_source_main_render()`, the two
//! draws `obs_source_video_render()` makes, exported as their hidden
//! wrappers `obs_source_video_render_render_filters()` and
//! `obs_source_video_render_main_render()`. Neither has `EXPORT`, so the
//! shims stay hidden (`rust-hidden.d`). `obs_source_main_render()` is also
//! the main draw of `obs_source_skip_video_filter()`, whose wrapper in
//! `obs-source.c.h` calls the export.
//!
//! Runs the safe core ([`crate::video_render_draws`]) over the C-owned
//! source: `filter_mutex`, every field read and store, the reference and
//! its release, the linear sRGB flag, the current effect and every draw
//! (`obs_source_video_render()`, `obs_source_default_render()` and
//! `source_render()`) are one access each through the adapters of
//! `obs-source-video-render-draws-fields.c.h`. Like the C, nothing checks
//! the source: the render passes a live one, inside the graphics context.
//! The source and effect pointers cross as they are.
//!
//! No intentional differences from C.

use core::ffi::c_void;

use crate::video_render_draws::{self, Host};

unsafe extern "C" {
    fn obs_source_video_render_draws_lock(source: *mut c_void);
    fn obs_source_video_render_draws_first_filter(source: *const c_void) -> *mut c_void;
    fn obs_source_video_render_draws_get_ref(source: *mut c_void) -> *mut c_void;
    fn obs_source_video_render_draws_unlock(source: *mut c_void);
    fn obs_source_video_render_draws_set_rendering_filter(source: *mut c_void, rendering: bool);
    fn obs_source_video_render_draws_video_render(source: *mut c_void);
    fn obs_source_video_render_draws_release(source: *mut c_void);
    fn obs_source_video_render_draws_flags(source: *const c_void) -> u32;
    fn obs_source_video_render_draws_has_filter_parent(source: *const c_void) -> bool;
    fn obs_source_video_render_draws_has_filters(source: *const c_void) -> bool;
    fn obs_source_video_render_draws_linear_srgb() -> bool;
    fn obs_source_video_render_draws_set_linear_srgb(linear_srgb: bool);
    fn obs_source_video_render_draws_default_render(source: *mut c_void);
    fn obs_source_video_render_draws_has_data(source: *const c_void) -> bool;
    fn obs_source_video_render_draws_effect() -> *mut c_void;
    fn obs_source_video_render_draws_source_render(source: *mut c_void, effect: *mut c_void);
}

/// A source as the C passes it; only the adapters dereference it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Source(*mut c_void);

impl Source {
    /// A C source.
    pub fn from_raw(ptr: *mut c_void) -> Self {
        Self(ptr)
    }

    /// The C source.
    pub fn as_raw(self) -> *mut c_void {
        self.0
    }
}

/// A non-NULL effect as `gs_get_effect()` gives it; never dereferenced.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Effect(*mut c_void);

impl Effect {
    /// The C effect.
    pub fn as_raw(self) -> *mut c_void {
        self.0
    }
}

/// `Some` for a non-NULL source.
fn some(ptr: *mut c_void) -> Option<Source> {
    (!ptr.is_null()).then_some(Source(ptr))
}

/// NULL for `None`.
fn raw(source: Option<Source>) -> *mut c_void {
    source.map_or(core::ptr::null_mut(), Source::as_raw)
}

/// libobs.
#[derive(Clone, Copy, Debug, Default)]
pub struct Libobs;

// SAFETY (every method): `source` is the caller's live source, or the
// reference taken on its first filter (NULL where the C passes NULL), as
// the core calls them; in the graphics context.
impl Host for Libobs {
    type Source = Source;
    type Effect = Effect;

    fn lock_filters(&self, source: Source) {
        // SAFETY: a live source.
        unsafe { obs_source_video_render_draws_lock(source.0) }
    }
    fn first_filter(&self, source: Source) -> Option<Source> {
        // SAFETY: a live source, its filter_mutex held.
        some(unsafe { obs_source_video_render_draws_first_filter(source.0) })
    }
    fn get_ref(&self, source: Option<Source>) -> Option<Source> {
        // SAFETY: obs_source_get_ref() takes NULL.
        some(unsafe { obs_source_video_render_draws_get_ref(raw(source)) })
    }
    fn unlock_filters(&self, source: Source) {
        // SAFETY: a live source whose filter_mutex the core locked.
        unsafe { obs_source_video_render_draws_unlock(source.0) }
    }
    fn set_rendering_filter(&self, source: Source, rendering: bool) {
        // SAFETY: a live source.
        unsafe { obs_source_video_render_draws_set_rendering_filter(source.0, rendering) }
    }
    fn video_render(&self, source: Option<Source>) {
        // SAFETY: obs_source_video_render() takes NULL.
        unsafe { obs_source_video_render_draws_video_render(raw(source)) }
    }
    fn release(&self, source: Option<Source>) {
        // SAFETY: obs_source_release() takes NULL; otherwise the reference
        // the core took.
        unsafe { obs_source_video_render_draws_release(raw(source)) }
    }
    fn output_flags(&self, source: Source) -> u32 {
        // SAFETY: a live source.
        unsafe { obs_source_video_render_draws_flags(source.0) }
    }
    fn has_filter_parent(&self, source: Source) -> bool {
        // SAFETY: a live source.
        unsafe { obs_source_video_render_draws_has_filter_parent(source.0) }
    }
    fn has_filters(&self, source: Source) -> bool {
        // SAFETY: a live source.
        unsafe { obs_source_video_render_draws_has_filters(source.0) }
    }
    fn linear_srgb(&self) -> bool {
        // SAFETY: in the graphics context.
        unsafe { obs_source_video_render_draws_linear_srgb() }
    }
    fn set_linear_srgb(&self, linear_srgb: bool) {
        // SAFETY: in the graphics context.
        unsafe { obs_source_video_render_draws_set_linear_srgb(linear_srgb) }
    }
    fn default_render(&self, source: Source) {
        // SAFETY: a live source, in the graphics context.
        unsafe { obs_source_video_render_draws_default_render(source.0) }
    }
    fn has_data(&self, source: Source) -> bool {
        // SAFETY: a live source.
        unsafe { obs_source_video_render_draws_has_data(source.0) }
    }
    fn current_effect(&self) -> Option<Effect> {
        // SAFETY: in the graphics context.
        let effect = unsafe { obs_source_video_render_draws_effect() };
        (!effect.is_null()).then_some(Effect(effect))
    }
    fn source_render(&self, source: Source, effect: Option<Effect>) {
        let effect = effect.map_or(core::ptr::null_mut(), Effect::as_raw);
        // SAFETY: a live source with data, in the graphics context; the
        // effect is NULL or the current one.
        unsafe { obs_source_video_render_draws_source_render(source.0, effect) }
    }
}

/// `obs_source_video_render_render_filters(source)`:
/// `obs_source_render_filters(source)`.
///
/// # Safety
/// `source` is a live source with at least one filter, drawn inside the
/// graphics context.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_source_video_render_render_filters(source: *mut c_void) {
    video_render_draws::render_filters(&Libobs, Source(source));
}

/// `obs_source_video_render_main_render(source)`:
/// `obs_source_main_render(source)`.
///
/// # Safety
/// `source` is a live source, drawn inside the graphics context.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_source_video_render_main_render(source: *mut c_void) {
    video_render_draws::main_render(&Libobs, Source(source));
}
