//! C ABI for `libobs/obs-source-async-render.c.h`:
//! `obs_source_render_async_video()`, which `source_render_video()` and
//! `obs_source_skip_video_filter()` run to draw the frame of an async
//! source, with its `rotate_async_video()` and `obs_source_draw_texture()`
//! steps. `obs-source.c.h` declares it without `EXPORT`, so the shim stays
//! hidden (`rust-hidden.d`).
//!
//! Runs the safe core ([`crate::async_render`]) over the C-owned source:
//! the fields, the profiler, the default effect and every graphics call are
//! one access each through the adapters of
//! `obs-source-async-render-fields.c.h`. Like the C, nothing checks the
//! source: the render passes a live one, inside the graphics context. The
//! effect, technique, param, texture, texrender and timer pointers cross as
//! they are.
//!
//! No intentional differences from C.

use core::ffi::{CStr, c_char, c_int, c_long, c_void};
use core::ptr::{self, NonNull};

use crate::async_render::{self, Host, Param};
use crate::draw_plan::Technique;

unsafe extern "C" {
    fn obs_source_async_render_texture(source: *const c_void) -> *mut c_void;
    fn obs_source_async_render_active(source: *mut c_void) -> bool;
    fn obs_source_async_render_stale(source: *mut c_void) -> bool;
    fn obs_source_async_render_begin(timer: *mut *mut c_void) -> u64;
    fn obs_source_async_render_end(source: *mut c_void, start: u64, timer: *mut c_void);
    fn obs_source_async_render_space(source: *const c_void) -> c_int;
    fn obs_source_async_render_default_effect() -> *mut c_void;
    fn obs_source_async_render_color_space() -> c_int;
    fn obs_source_async_render_linear_srgb() -> bool;
    fn obs_source_async_render_linear_alpha(source: *const c_void) -> bool;
    fn obs_source_async_render_sdr_white_level() -> f32;
    fn obs_source_async_render_set_linear_srgb(linear_srgb: bool) -> bool;
    fn obs_source_async_render_technique(effect: *mut c_void, technique: c_int) -> *mut c_void;
    fn obs_source_async_render_param(effect: *mut c_void, name: *const c_char) -> *mut c_void;
    fn obs_source_async_render_set_float(param: *mut c_void, value: f32);
    fn obs_source_async_render_technique_begin(tech: *mut c_void);
    fn obs_source_async_render_begin_pass(tech: *mut c_void, pass: usize);
    fn obs_source_async_render_rotation(source: *const c_void) -> c_long;
    fn obs_source_async_render_matrix_push();
    fn obs_source_async_render_width(source: *const c_void) -> u32;
    fn obs_source_async_render_height(source: *const c_void) -> u32;
    fn obs_source_async_render_translate3f(x: f32, y: f32, z: f32);
    fn obs_source_async_render_rotaa4f(x: f32, y: f32, z: f32, angle: f32);
    fn obs_source_async_render_blend_push();
    fn obs_source_async_render_blend_function(src: c_int, dest: c_int);
    fn obs_source_async_render_texrender(source: *const c_void) -> *mut c_void;
    fn obs_source_async_render_texrender_texture(texrender: *const c_void) -> *mut c_void;
    fn obs_source_async_render_framebuffer_srgb() -> bool;
    fn obs_source_async_render_enable_framebuffer_srgb(enable: bool);
    fn obs_source_async_render_set_texture_srgb(param: *mut c_void, tex: *mut c_void);
    fn obs_source_async_render_set_texture(param: *mut c_void, tex: *mut c_void);
    fn obs_source_async_render_flip(source: *const c_void) -> bool;
    fn obs_source_async_render_draw_sprite(tex: *mut c_void, flip: u32, width: u32, height: u32);
    fn obs_source_async_render_blend_pop();
    fn obs_source_async_render_matrix_pop();
    fn obs_source_async_render_end_pass(tech: *mut c_void);
    fn obs_source_async_render_technique_end(tech: *mut c_void);
}

/// The caller's live source.
#[derive(Clone, Copy)]
struct Source(*mut c_void);

/// `gs_effect_t *`, as `obs_get_base_effect()` gave it.
#[derive(Clone, Copy)]
struct Effect(*mut c_void);

/// `gs_technique_t *`, NULL included.
#[derive(Clone, Copy)]
struct Tech(*mut c_void);

/// `gs_eparam_t *`, NULL included.
#[derive(Clone, Copy)]
struct EffectParam(*mut c_void);

/// A non-null `gs_texture_t *`.
#[derive(Clone, Copy)]
struct Texture(NonNull<c_void>);

/// A non-null `gs_texrender_t *`.
#[derive(Clone, Copy)]
struct Texrender(NonNull<c_void>);

/// The `gs_timer_t *` the profiler's begin left, NULL included.
#[derive(Clone, Copy)]
struct Timer(*mut c_void);

/// `enum obs_source_draw_technique` as the C's `int` (0 to 5).
fn technique_value(technique: Technique) -> c_int {
    c_int::try_from(technique.value()).unwrap_or_default()
}

/// The live libobs source the caller hands over.
struct Libobs;

// SAFETY (every method): `source` is the caller's live, non-null source,
// rendered in the graphics context; the effect, technique, param, texture,
// texrender and timer are the ones the adapters gave, as the core passes
// them back.
impl Host for Libobs {
    type Source = Source;
    type Effect = Effect;
    type Technique = Tech;
    type Param = EffectParam;
    type Texture = Texture;
    type Texrender = Texrender;
    type Timer = Timer;
    fn first_texture(&self, source: Source) -> Option<Texture> {
        // SAFETY: a live source.
        NonNull::new(unsafe { obs_source_async_render_texture(source.0) }).map(Texture)
    }
    fn async_active(&self, source: Source) -> bool {
        // SAFETY: a live source.
        unsafe { obs_source_async_render_active(source.0) }
    }
    fn async_textures_stale(&self, source: Source) -> bool {
        // SAFETY: a live source.
        unsafe { obs_source_async_render_stale(source.0) }
    }
    fn render_begin(&self) -> (u64, Timer) {
        let mut timer = ptr::null_mut();
        // SAFETY: a valid slot for the timer, NULL as the C starts it.
        let start = unsafe { obs_source_async_render_begin(&mut timer) };
        (start, Timer(timer))
    }
    fn render_end(&self, source: Source, start: u64, timer: Timer) {
        // SAFETY: a live source and the begin's start and timer.
        unsafe { obs_source_async_render_end(source.0, start, timer.0) }
    }
    fn source_space(&self, source: Source) -> i32 {
        // SAFETY: a live source.
        unsafe { obs_source_async_render_space(source.0) }
    }
    fn default_effect(&self) -> Effect {
        // SAFETY: libobs is up while a source renders.
        Effect(unsafe { obs_source_async_render_default_effect() })
    }
    fn color_space(&self) -> i32 {
        // SAFETY: in the graphics context.
        unsafe { obs_source_async_render_color_space() }
    }
    fn linear_srgb(&self) -> bool {
        // SAFETY: in the graphics context.
        unsafe { obs_source_async_render_linear_srgb() }
    }
    fn async_linear_alpha(&self, source: Source) -> bool {
        // SAFETY: a live source.
        unsafe { obs_source_async_render_linear_alpha(source.0) }
    }
    fn sdr_white_level(&self) -> f32 {
        // SAFETY: libobs is up while a source renders.
        unsafe { obs_source_async_render_sdr_white_level() }
    }
    fn set_linear_srgb(&self, linear_srgb: bool) -> bool {
        // SAFETY: in the graphics context.
        unsafe { obs_source_async_render_set_linear_srgb(linear_srgb) }
    }
    fn technique(&self, effect: Effect, technique: Technique) -> Tech {
        // SAFETY: the default effect, in the graphics context.
        Tech(unsafe { obs_source_async_render_technique(effect.0, technique_value(technique)) })
    }
    fn param(&self, effect: Effect, param: Param) -> EffectParam {
        let name: &CStr = param.name();
        // SAFETY: the default effect and a NUL-terminated name.
        EffectParam(unsafe { obs_source_async_render_param(effect.0, name.as_ptr()) })
    }
    fn set_float(&self, param: EffectParam, value: f32) {
        // SAFETY: the param the lookup gave, NULL included (checked there).
        unsafe { obs_source_async_render_set_float(param.0, value) }
    }
    fn technique_begin(&self, tech: Tech) {
        // SAFETY: the technique the lookup gave, NULL included (checked
        // there).
        unsafe { obs_source_async_render_technique_begin(tech.0) }
    }
    fn technique_begin_pass(&self, tech: Tech, pass: usize) {
        // SAFETY: the technique the lookup gave, NULL included.
        unsafe { obs_source_async_render_begin_pass(tech.0, pass) }
    }
    fn async_rotation(&self, source: Source) -> c_long {
        // SAFETY: a live source.
        unsafe { obs_source_async_render_rotation(source.0) }
    }
    fn matrix_push(&self) {
        // SAFETY: in the graphics context.
        unsafe { obs_source_async_render_matrix_push() }
    }
    fn async_width(&self, source: Source) -> u32 {
        // SAFETY: a live source.
        unsafe { obs_source_async_render_width(source.0) }
    }
    fn async_height(&self, source: Source) -> u32 {
        // SAFETY: a live source.
        unsafe { obs_source_async_render_height(source.0) }
    }
    fn matrix_translate3f(&self, x: f32, y: f32, z: f32) {
        // SAFETY: in the graphics context.
        unsafe { obs_source_async_render_translate3f(x, y, z) }
    }
    fn matrix_rotaa4f(&self, x: f32, y: f32, z: f32, angle: f32) {
        // SAFETY: in the graphics context.
        unsafe { obs_source_async_render_rotaa4f(x, y, z, angle) }
    }
    fn blend_state_push(&self) {
        // SAFETY: in the graphics context.
        unsafe { obs_source_async_render_blend_push() }
    }
    fn blend_function(&self, src: i32, dest: i32) {
        // SAFETY: in the graphics context; two gs_blend_type values.
        unsafe { obs_source_async_render_blend_function(src, dest) }
    }
    fn async_texrender(&self, source: Source) -> Option<Texrender> {
        // SAFETY: a live source.
        NonNull::new(unsafe { obs_source_async_render_texrender(source.0) }).map(Texrender)
    }
    fn texrender_texture(&self, texrender: Texrender) -> Option<Texture> {
        // SAFETY: the source's texrender, in the graphics context.
        NonNull::new(unsafe { obs_source_async_render_texrender_texture(texrender.0.as_ptr()) })
            .map(Texture)
    }
    fn framebuffer_srgb_enabled(&self) -> bool {
        // SAFETY: in the graphics context.
        unsafe { obs_source_async_render_framebuffer_srgb() }
    }
    fn enable_framebuffer_srgb(&self, enable: bool) {
        // SAFETY: in the graphics context.
        unsafe { obs_source_async_render_enable_framebuffer_srgb(enable) }
    }
    fn set_texture_srgb(&self, param: EffectParam, tex: Texture) {
        // SAFETY: the param the lookup gave and a live texture.
        unsafe { obs_source_async_render_set_texture_srgb(param.0, tex.0.as_ptr()) }
    }
    fn set_texture(&self, param: EffectParam, tex: Texture) {
        // SAFETY: the param the lookup gave and a live texture.
        unsafe { obs_source_async_render_set_texture(param.0, tex.0.as_ptr()) }
    }
    fn async_flip(&self, source: Source) -> bool {
        // SAFETY: a live source.
        unsafe { obs_source_async_render_flip(source.0) }
    }
    fn draw_sprite(&self, tex: Texture, flip: u32, width: u32, height: u32) {
        // SAFETY: a live texture, inside the technique's pass.
        unsafe { obs_source_async_render_draw_sprite(tex.0.as_ptr(), flip, width, height) }
    }
    fn blend_state_pop(&self) {
        // SAFETY: in the graphics context, after the core's push.
        unsafe { obs_source_async_render_blend_pop() }
    }
    fn matrix_pop(&self) {
        // SAFETY: in the graphics context, after the core's push.
        unsafe { obs_source_async_render_matrix_pop() }
    }
    fn technique_end_pass(&self, tech: Tech) {
        // SAFETY: the technique whose pass the core began.
        unsafe { obs_source_async_render_end_pass(tech.0) }
    }
    fn technique_end(&self, tech: Tech) {
        // SAFETY: the technique the core began.
        unsafe { obs_source_async_render_technique_end(tech.0) }
    }
}

/// `obs_source_render_async_video(source)`.
///
/// # Safety
/// `source` is a live async source, rendered in the graphics context.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_source_render_async_video(source: *mut c_void) {
    async_render::render_async_video(&Libobs, Source(source));
}
