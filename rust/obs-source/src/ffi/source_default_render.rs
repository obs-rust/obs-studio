//! C ABI of `obs_source_default_render()` (`obs.h`, `EXPORT`, in
//! `libobs/cmake/rust-exports.d`). Every read and draw stays behind the
//! adapters of `obs-source-default-render-fields.c.h`.
use crate::default_render::{DefaultRender, default_render};
use core::ffi::c_void;
use core::ptr::NonNull;

unsafe extern "C" {
    fn obs_source_default_render_has_data(source: *const c_void) -> bool;
    fn obs_source_default_render_effect() -> *mut c_void;
    fn obs_source_default_render_technique(effect: *mut c_void) -> *mut c_void;
    fn obs_source_default_render_begin(tech: *mut c_void) -> usize;
    fn obs_source_default_render_begin_pass(tech: *mut c_void, pass: usize);
    fn obs_source_default_render_draw(source: *mut c_void, effect: *mut c_void);
    fn obs_source_default_render_end_pass(tech: *mut c_void);
    fn obs_source_default_render_end(tech: *mut c_void);
}

/// A source as the C passes it; only the adapters dereference it. The C
/// has no NULL check (callers pass a live source), so neither does this.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Source(*mut c_void);

impl Source {
    /// A C source.
    pub fn from_raw(ptr: NonNull<c_void>) -> Self {
        Self(ptr.as_ptr())
    }
}

/// A `gs_effect_t *` (possibly NULL); only the adapters pass it on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Effect(*mut c_void);

/// A `gs_technique_t *` (possibly NULL); only the adapters pass it on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Technique(*mut c_void);

/// libobs.
#[derive(Clone, Copy, Debug, Default)]
pub struct Libobs;

impl DefaultRender for Libobs {
    type Source = Source;
    type Effect = Effect;
    type Technique = Technique;

    fn has_data(&mut self, source: Source) -> bool {
        // SAFETY: the caller's source, which the C dereferences unchecked.
        unsafe { obs_source_default_render_has_data(source.0) }
    }
    fn default_effect(&mut self) -> Effect {
        // SAFETY: reads the core's default effect, as the C does.
        Effect(unsafe { obs_source_default_render_effect() })
    }
    fn draw_technique(&mut self, effect: Effect) -> Technique {
        // SAFETY: the core's effect, on the graphics thread.
        Technique(unsafe { obs_source_default_render_technique(effect.0) })
    }
    fn technique_begin(&mut self, tech: Technique) -> usize {
        // SAFETY: the effect's technique, on the graphics thread.
        unsafe { obs_source_default_render_begin(tech.0) }
    }
    fn begin_pass(&mut self, tech: Technique, pass: usize) {
        // SAFETY: the begun technique and one of its passes.
        unsafe { obs_source_default_render_begin_pass(tech.0, pass) }
    }
    fn source_render(&mut self, source: Source, effect: Effect) {
        // SAFETY: the caller's source with data, on the graphics thread.
        unsafe { obs_source_default_render_draw(source.0, effect.0) }
    }
    fn end_pass(&mut self, tech: Technique) {
        // SAFETY: the technique whose pass began.
        unsafe { obs_source_default_render_end_pass(tech.0) }
    }
    fn technique_end(&mut self, tech: Technique) {
        // SAFETY: the begun technique.
        unsafe { obs_source_default_render_end(tech.0) }
    }
}

/// `obs_source_default_render()`.
///
/// # Safety
/// `source` is a live source (a NULL one is dereferenced, as in the C);
/// called on the graphics thread, where the original may be.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_source_default_render(source: *mut c_void) {
    default_render(&mut Libobs, Source(source));
}
