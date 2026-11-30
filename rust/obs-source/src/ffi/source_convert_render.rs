//! C ABI for `libobs/obs-source-convert-render.c.h`: `source_render()`,
//! the draw behind `obs_source_default_render()` and
//! `obs_source_main_render()`, through its hidden wrapper
//! `obs_source_default_render_source_render()`. `obs-source.c.h` declares
//! it without `EXPORT`, so the shim stays hidden (`rust-hidden.d`).
//!
//! Runs the safe core ([`crate::convert_render`]) over the C-owned source:
//! the profiler, the fields, the colour space query, the base size and
//! every graphics call are one access each through the adapters of
//! `obs-source-convert-render-fields.c.h`. Like the C, nothing checks the
//! source: the render passes a live one, inside the graphics context. The
//! data, effect, technique, param, texture, texrender and timer pointers
//! cross as they are.
//!
//! No intentional differences from C.

use core::ffi::{CStr, c_char, c_int, c_void};
use core::ptr::{self, NonNull};

use crate::convert_render::{self, Host, Param};
use crate::draw_plan::Technique;

unsafe extern "C" {
    fn obs_source_convert_render_begin(timer: *mut *mut c_void) -> u64;
    fn obs_source_convert_render_end(source: *mut c_void, start: u64, timer: *mut c_void);
    fn obs_source_convert_render_data(source: *const c_void) -> *mut c_void;
    fn obs_source_convert_render_color_space() -> c_int;
    fn obs_source_convert_render_source_space(source: *mut c_void, current: c_int) -> c_int;
    fn obs_source_convert_render_format(space: c_int) -> c_int;
    fn obs_source_convert_render_sdr_white_level() -> f32;
    fn obs_source_convert_render_texrender(source: *const c_void) -> *mut c_void;
    fn obs_source_convert_render_set_texrender(source: *mut c_void, texrender: *mut c_void);
    fn obs_source_convert_render_texrender_format(texrender: *const c_void) -> c_int;
    fn obs_source_convert_render_texrender_destroy(texrender: *mut c_void);
    fn obs_source_convert_render_texrender_create(format: c_int, zsformat: c_int) -> *mut c_void;
    fn obs_source_convert_render_texrender_reset(texrender: *mut c_void);
    fn obs_source_convert_render_width(source: *mut c_void) -> u32;
    fn obs_source_convert_render_height(source: *mut c_void) -> u32;
    fn obs_source_convert_render_texrender_begin(
        texrender: *mut c_void,
        cx: u32,
        cy: u32,
        space: c_int,
    ) -> bool;
    fn obs_source_convert_render_enable_blending(enable: bool);
    fn obs_source_convert_render_clear(flags: u32, color: *const [f32; 4], depth: f32, stencil: u8);
    fn obs_source_convert_render_ortho(
        left: f32,
        right: f32,
        top: f32,
        bottom: f32,
        znear: f32,
        zfar: f32,
    );
    fn obs_source_convert_render_video_render(
        source: *mut c_void,
        data: *mut c_void,
        effect: *mut c_void,
    );
    fn obs_source_convert_render_texrender_end(texrender: *mut c_void);
    fn obs_source_convert_render_default_effect() -> *mut c_void;
    fn obs_source_convert_render_technique(effect: *mut c_void, technique: c_int) -> *mut c_void;
    fn obs_source_convert_render_framebuffer_srgb() -> bool;
    fn obs_source_convert_render_enable_framebuffer_srgb(enable: bool);
    fn obs_source_convert_render_texrender_texture(texrender: *const c_void) -> *mut c_void;
    fn obs_source_convert_render_param(effect: *mut c_void, name: *const c_char) -> *mut c_void;
    fn obs_source_convert_render_set_texture_srgb(param: *mut c_void, tex: *mut c_void);
    fn obs_source_convert_render_set_float(param: *mut c_void, value: f32);
    fn obs_source_convert_render_blend_push();
    fn obs_source_convert_render_blend_function(src: c_int, dest: c_int);
    fn obs_source_convert_render_technique_begin(tech: *mut c_void) -> usize;
    fn obs_source_convert_render_begin_pass(tech: *mut c_void, pass: usize);
    fn obs_source_convert_render_draw_sprite(tex: *mut c_void, flip: u32, width: u32, height: u32);
    fn obs_source_convert_render_end_pass(tech: *mut c_void);
    fn obs_source_convert_render_technique_end(tech: *mut c_void);
    fn obs_source_convert_render_blend_pop();
}

/// The caller's live source.
#[derive(Clone, Copy)]
struct Source(*mut c_void);

/// `context.data`, NULL included.
#[derive(Clone, Copy)]
struct Data(*mut c_void);

/// `gs_effect_t *`, NULL included.
#[derive(Clone, Copy)]
struct Effect(*mut c_void);

/// `gs_technique_t *`, NULL included.
#[derive(Clone, Copy)]
struct Tech(*mut c_void);

/// `gs_eparam_t *`, NULL included.
#[derive(Clone, Copy)]
struct EffectParam(*mut c_void);

/// `gs_texture_t *`, NULL included.
#[derive(Clone, Copy)]
struct Texture(*mut c_void);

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

/// The texrender as the C passes it, NULL for `None`.
fn texrender_ptr(texrender: Option<Texrender>) -> *mut c_void {
    texrender.map_or(ptr::null_mut(), |t| t.0.as_ptr())
}

/// The live libobs source the caller hands over.
struct Libobs;

// SAFETY (every method): `source` is the caller's live, non-null source,
// rendered in the graphics context; the data, effect, technique, param,
// texture, texrender and timer are the ones the caller and the adapters
// gave, as the core passes them back.
impl Host for Libobs {
    type Source = Source;
    type Data = Data;
    type Effect = Effect;
    type Technique = Tech;
    type Param = EffectParam;
    type Texture = Texture;
    type Texrender = Texrender;
    type Timer = Timer;
    fn render_begin(&self) -> (u64, Timer) {
        let mut timer = ptr::null_mut();
        // SAFETY: a valid slot for the timer, NULL as the C starts it.
        let start = unsafe { obs_source_convert_render_begin(&mut timer) };
        (start, Timer(timer))
    }
    fn render_end(&self, source: Source, start: u64, timer: Timer) {
        // SAFETY: a live source and the begin's start and timer.
        unsafe { obs_source_convert_render_end(source.0, start, timer.0) }
    }
    fn data(&self, source: Source) -> Data {
        // SAFETY: a live source.
        Data(unsafe { obs_source_convert_render_data(source.0) })
    }
    fn color_space(&self) -> i32 {
        // SAFETY: in the graphics context.
        unsafe { obs_source_convert_render_color_space() }
    }
    fn source_color_space(&self, source: Source, current: i32) -> i32 {
        // SAFETY: a live source.
        unsafe { obs_source_convert_render_source_space(source.0, current) }
    }
    fn format_from_space(&self, space: i32) -> i32 {
        // SAFETY: a plain value lookup.
        unsafe { obs_source_convert_render_format(space) }
    }
    fn sdr_white_level(&self) -> f32 {
        // SAFETY: libobs is up while a source renders.
        unsafe { obs_source_convert_render_sdr_white_level() }
    }
    fn texrender(&self, source: Source) -> Option<Texrender> {
        // SAFETY: a live source.
        NonNull::new(unsafe { obs_source_convert_render_texrender(source.0) }).map(Texrender)
    }
    fn set_texrender(&self, source: Source, texrender: Option<Texrender>) {
        // SAFETY: a live source; the texrender is NULL or one the adapters
        // made.
        unsafe { obs_source_convert_render_set_texrender(source.0, texrender_ptr(texrender)) }
    }
    fn texrender_format(&self, texrender: Option<Texrender>) -> i32 {
        // SAFETY: the source's texrender or NULL (checked there), in the
        // graphics context.
        unsafe { obs_source_convert_render_texrender_format(texrender_ptr(texrender)) }
    }
    fn texrender_destroy(&self, texrender: Option<Texrender>) {
        // SAFETY: the source's texrender or NULL (checked there), cleared
        // from the source next.
        unsafe { obs_source_convert_render_texrender_destroy(texrender_ptr(texrender)) }
    }
    fn texrender_create(&self, format: i32, zsformat: i32) -> Option<Texrender> {
        // SAFETY: in the graphics context.
        NonNull::new(unsafe { obs_source_convert_render_texrender_create(format, zsformat) })
            .map(Texrender)
    }
    fn texrender_reset(&self, texrender: Option<Texrender>) {
        // SAFETY: the source's texrender or NULL (checked there).
        unsafe { obs_source_convert_render_texrender_reset(texrender_ptr(texrender)) }
    }
    fn base_width(&self, source: Source) -> u32 {
        // SAFETY: a live source.
        unsafe { obs_source_convert_render_width(source.0) }
    }
    fn base_height(&self, source: Source) -> u32 {
        // SAFETY: a live source.
        unsafe { obs_source_convert_render_height(source.0) }
    }
    fn texrender_begin(&self, texrender: Option<Texrender>, cx: u32, cy: u32, space: i32) -> bool {
        // SAFETY: the source's texrender or NULL (checked there), in the
        // graphics context.
        unsafe {
            obs_source_convert_render_texrender_begin(texrender_ptr(texrender), cx, cy, space)
        }
    }
    fn enable_blending(&self, enable: bool) {
        // SAFETY: in the graphics context.
        unsafe { obs_source_convert_render_enable_blending(enable) }
    }
    fn clear(&self, flags: u32, color: [f32; 4], depth: f32, stencil: u8) {
        // SAFETY: in the graphics context; `color` is a `struct vec4`'s
        // four floats, live for the call.
        unsafe { obs_source_convert_render_clear(flags, &color, depth, stencil) }
    }
    fn ortho(&self, left: f32, right: f32, top: f32, bottom: f32, znear: f32, zfar: f32) {
        // SAFETY: in the graphics context.
        unsafe { obs_source_convert_render_ortho(left, right, top, bottom, znear, zfar) }
    }
    fn video_render(&self, source: Source, data: Data, effect: Effect) {
        // SAFETY: a live source with a video_render (the caller's route
        // checked it), its data and the caller's effect.
        unsafe { obs_source_convert_render_video_render(source.0, data.0, effect.0) }
    }
    fn texrender_end(&self, texrender: Option<Texrender>) {
        // SAFETY: the source's texrender or NULL (checked there).
        unsafe { obs_source_convert_render_texrender_end(texrender_ptr(texrender)) }
    }
    fn default_effect(&self) -> Effect {
        // SAFETY: libobs is up while a source renders.
        Effect(unsafe { obs_source_convert_render_default_effect() })
    }
    fn technique(&self, effect: Effect, technique: Technique) -> Tech {
        // SAFETY: the default effect, in the graphics context.
        Tech(unsafe { obs_source_convert_render_technique(effect.0, technique_value(technique)) })
    }
    fn framebuffer_srgb_enabled(&self) -> bool {
        // SAFETY: in the graphics context.
        unsafe { obs_source_convert_render_framebuffer_srgb() }
    }
    fn enable_framebuffer_srgb(&self, enable: bool) {
        // SAFETY: in the graphics context.
        unsafe { obs_source_convert_render_enable_framebuffer_srgb(enable) }
    }
    fn texrender_texture(&self, texrender: Option<Texrender>) -> Texture {
        // SAFETY: the source's texrender or NULL (checked there).
        Texture(unsafe { obs_source_convert_render_texrender_texture(texrender_ptr(texrender)) })
    }
    fn param(&self, effect: Effect, param: Param) -> EffectParam {
        let name: &CStr = param.name();
        // SAFETY: the default effect and a NUL-terminated name.
        EffectParam(unsafe { obs_source_convert_render_param(effect.0, name.as_ptr()) })
    }
    fn set_texture_srgb(&self, param: EffectParam, tex: Texture) {
        // SAFETY: the param the lookup gave and the texrender's texture,
        // each NULL included (checked there).
        unsafe { obs_source_convert_render_set_texture_srgb(param.0, tex.0) }
    }
    fn set_float(&self, param: EffectParam, value: f32) {
        // SAFETY: the param the lookup gave, NULL included (checked there).
        unsafe { obs_source_convert_render_set_float(param.0, value) }
    }
    fn blend_state_push(&self) {
        // SAFETY: in the graphics context.
        unsafe { obs_source_convert_render_blend_push() }
    }
    fn blend_function(&self, src: i32, dest: i32) {
        // SAFETY: in the graphics context; two gs_blend_type values.
        unsafe { obs_source_convert_render_blend_function(src, dest) }
    }
    fn technique_begin(&self, tech: Tech) -> usize {
        // SAFETY: the technique the lookup gave, NULL included (checked
        // there).
        unsafe { obs_source_convert_render_technique_begin(tech.0) }
    }
    fn technique_begin_pass(&self, tech: Tech, pass: usize) {
        // SAFETY: the technique the core began.
        unsafe { obs_source_convert_render_begin_pass(tech.0, pass) }
    }
    fn draw_sprite(&self, tex: Texture, flip: u32, width: u32, height: u32) {
        // SAFETY: the texrender's texture, inside the technique's pass.
        unsafe { obs_source_convert_render_draw_sprite(tex.0, flip, width, height) }
    }
    fn technique_end_pass(&self, tech: Tech) {
        // SAFETY: the technique whose pass the core began.
        unsafe { obs_source_convert_render_end_pass(tech.0) }
    }
    fn technique_end(&self, tech: Tech) {
        // SAFETY: the technique the core began.
        unsafe { obs_source_convert_render_technique_end(tech.0) }
    }
    fn blend_state_pop(&self) {
        // SAFETY: in the graphics context, after the core's push.
        unsafe { obs_source_convert_render_blend_pop() }
    }
}

/// `obs_source_default_render_source_render(source, effect)`: the hidden
/// wrapper of `source_render()`.
///
/// # Safety
/// `source` is a live source with a `video_render`, rendered in the
/// graphics context; `effect` is NULL or a live effect.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_source_default_render_source_render(
    source: *mut c_void,
    effect: *mut c_void,
) {
    convert_render::source_render(&Libobs, Source(source), Effect(effect));
}
