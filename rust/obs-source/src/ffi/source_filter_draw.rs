//! C ABI of `render_filter_bypass()` and `render_filter_tex()` through their
//! hidden wrappers `obs_source_process_filter_end_render_bypass()` and
//! `obs_source_process_filter_end_render_tex()` (no `EXPORT`, in
//! `libobs/cmake/rust-hidden.d`), which
//! `obs-source-process-filter-end-fields.c.h` calls. Every graphics call and
//! the target's render stay behind the adapters of
//! `obs-source-filter-draw-fields.c.h`.
use crate::filter_draw::{FilterDraw, render_bypass, render_tex};
use core::ffi::{c_char, c_void};

unsafe extern "C" {
    fn obs_source_filter_draw_technique(
        effect: *mut c_void,
        tech_name: *const c_char,
    ) -> *mut c_void;
    fn obs_source_filter_draw_image_param(effect: *mut c_void) -> *mut c_void;
    fn obs_source_filter_draw_linear_srgb() -> bool;
    fn obs_source_filter_draw_framebuffer_srgb_enabled() -> bool;
    fn obs_source_filter_draw_enable_framebuffer_srgb(enable: bool);
    fn obs_source_filter_draw_set_texture_srgb(param: *mut c_void, tex: *mut c_void);
    fn obs_source_filter_draw_set_texture(param: *mut c_void, tex: *mut c_void);
    fn obs_source_filter_draw_begin(tech: *mut c_void) -> usize;
    fn obs_source_filter_draw_begin_pass(tech: *mut c_void, pass: usize);
    fn obs_source_filter_draw_video_render(target: *mut c_void);
    fn obs_source_filter_draw_sprite(tex: *mut c_void, flip: u32, width: u32, height: u32);
    fn obs_source_filter_draw_end_pass(tech: *mut c_void);
    fn obs_source_filter_draw_end(tech: *mut c_void);
}

/// The filter's target as the C passes it; only libobs dereferences it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Source(*mut c_void);

impl Source {
    /// The C pointer, as the caller passes it.
    pub fn from_raw(ptr: *mut c_void) -> Self {
        Self(ptr)
    }
}

/// A `gs_effect_t *` (possibly NULL); only libobs dereferences it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Effect(*mut c_void);

impl Effect {
    /// The C pointer, as the caller passes it.
    pub fn from_raw(ptr: *mut c_void) -> Self {
        Self(ptr)
    }
}

/// A technique name as the C passes it; only libobs reads it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Name(*const c_char);

impl Name {
    /// The C pointer, as the caller passes it.
    pub fn from_raw(ptr: *const c_char) -> Self {
        Self(ptr)
    }
}

/// A `gs_technique_t *` (possibly NULL); only libobs dereferences it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Technique(*mut c_void);

/// A `gs_eparam_t *` (possibly NULL); only libobs dereferences it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Param(*mut c_void);

/// A `gs_texture_t *` as the C passes it; only libobs dereferences it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Texture(*mut c_void);

impl Texture {
    /// The C pointer, as the caller passes it.
    pub fn from_raw(ptr: *mut c_void) -> Self {
        Self(ptr)
    }
}

/// libobs.
#[derive(Clone, Copy, Debug, Default)]
pub struct Libobs;

impl FilterDraw for Libobs {
    type Source = Source;
    type Effect = Effect;
    type Name = Name;
    type Technique = Technique;
    type Param = Param;
    type Texture = Texture;

    fn technique(&mut self, effect: Effect, name: Name) -> Technique {
        // SAFETY: the caller's effect and name, on the graphics thread.
        Technique(unsafe { obs_source_filter_draw_technique(effect.0, name.0) })
    }
    fn image_param(&mut self, effect: Effect) -> Param {
        // SAFETY: the caller's effect, on the graphics thread.
        Param(unsafe { obs_source_filter_draw_image_param(effect.0) })
    }
    fn linear_srgb(&mut self) -> bool {
        // SAFETY: on the graphics thread, where the filter draws.
        unsafe { obs_source_filter_draw_linear_srgb() }
    }
    fn framebuffer_srgb_enabled(&mut self) -> bool {
        // SAFETY: on the graphics thread, where the filter draws.
        unsafe { obs_source_filter_draw_framebuffer_srgb_enabled() }
    }
    fn enable_framebuffer_srgb(&mut self, enable: bool) {
        // SAFETY: on the graphics thread, where the filter draws.
        unsafe { obs_source_filter_draw_enable_framebuffer_srgb(enable) }
    }
    fn set_texture_srgb(&mut self, param: Param, tex: Texture) {
        // SAFETY: the effect's parameter and the caller's texture.
        unsafe { obs_source_filter_draw_set_texture_srgb(param.0, tex.0) }
    }
    fn set_texture(&mut self, param: Param, tex: Texture) {
        // SAFETY: the effect's parameter and the caller's texture.
        unsafe { obs_source_filter_draw_set_texture(param.0, tex.0) }
    }
    fn technique_begin(&mut self, tech: Technique) -> usize {
        // SAFETY: the effect's technique, on the graphics thread.
        unsafe { obs_source_filter_draw_begin(tech.0) }
    }
    fn begin_pass(&mut self, tech: Technique, pass: usize) {
        // SAFETY: the begun technique and one of its passes.
        unsafe { obs_source_filter_draw_begin_pass(tech.0, pass) }
    }
    fn video_render(&mut self, target: Source) {
        // SAFETY: the filter's target, on the graphics thread.
        unsafe { obs_source_filter_draw_video_render(target.0) }
    }
    fn draw_sprite(&mut self, tex: Texture, flip: u32, width: u32, height: u32) {
        // SAFETY: the caller's texture, inside a begun pass.
        unsafe { obs_source_filter_draw_sprite(tex.0, flip, width, height) }
    }
    fn end_pass(&mut self, tech: Technique) {
        // SAFETY: the technique whose pass began.
        unsafe { obs_source_filter_draw_end_pass(tech.0) }
    }
    fn technique_end(&mut self, tech: Technique) {
        // SAFETY: the begun technique.
        unsafe { obs_source_filter_draw_end(tech.0) }
    }
}

/// `obs_source_process_filter_end_render_bypass()`, `render_filter_bypass()`.
///
/// # Safety
/// As the original: `target`, `effect` and `tech_name` are what
/// `obs_source_process_filter_tech_end()` passes (a live target, the
/// filter's effect or NULL, a NUL-terminated name), on the graphics thread.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_source_process_filter_end_render_bypass(
    target: *mut c_void,
    effect: *mut c_void,
    tech_name: *const c_char,
) {
    render_bypass(&mut Libobs, Source(target), Effect(effect), Name(tech_name));
}

/// `obs_source_process_filter_end_render_tex()`, `render_filter_tex()`.
///
/// # Safety
/// As the original: `tex`, `effect` and `tech_name` are what
/// `obs_source_process_filter_tech_end()` passes (the filter's live
/// texture, its effect or NULL, a NUL-terminated name), on the graphics
/// thread.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_source_process_filter_end_render_tex(
    tex: *mut c_void,
    effect: *mut c_void,
    width: u32,
    height: u32,
    tech_name: *const c_char,
) {
    render_tex(
        &mut Libobs,
        Texture(tex),
        Effect(effect),
        width,
        height,
        Name(tech_name),
    );
}
