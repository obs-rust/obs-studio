//! C ABI for `libobs/obs-source-async-textures.c.h`:
//! `update_async_textures()` and `update_async_texture()`, which
//! `obs_source_update_async_video()`, the deinterlace update,
//! `obs_source_set_video_frame_internal()` and
//! `obs_source_show_preloaded_video()` run to upload an async frame into the
//! source's textures, with their `update_async_texrender()` and
//! `upload_raw_frame()` steps. `obs-internal.h` declares them without
//! `EXPORT`, so the shims stay hidden (`rust-hidden.d`).
//!
//! Runs the safe core ([`crate::async_textures`]) over the C-owned source
//! and frame: the fields, the frame's planes and colour data, the effect,
//! the HLG exponent and every graphics call are one access each through the
//! adapters of `obs-source-async-textures-fields.c.h`. The texture array is
//! the caller's (`source->async_textures`, `async_prev_textures`, or
//! `update_async_texture()`'s own array of one texture and seven NULLs),
//! each plane read where the C reads it. Like the C, nothing checks the
//! source, the frame or the array: the callers pass live ones, inside the
//! graphics context. The effect, technique, param, texture and texrender
//! pointers cross as they are.
//!
//! No intentional differences from C.

use core::ffi::{CStr, c_char, c_int, c_void};
use core::ptr::{self, NonNull};

use crate::async_textures::{self, Host, MAX_AV_PLANES, Param};

unsafe extern "C" {
    fn obs_source_async_textures_frame_flip(frame: *const c_void) -> bool;
    fn obs_source_async_textures_frame_flags(frame: *const c_void) -> u8;
    fn obs_source_async_textures_frame_format(frame: *const c_void) -> c_int;
    fn obs_source_async_textures_frame_full_range(frame: *const c_void) -> bool;
    fn obs_source_async_textures_frame_trc(frame: *const c_void) -> u8;
    fn obs_source_async_textures_frame_max_luminance(frame: *const c_void) -> u16;
    fn obs_source_async_textures_frame_color_row(frame: *const c_void, row: usize, out: *mut f32);
    fn obs_source_async_textures_set_flip(source: *mut c_void, flip: bool);
    fn obs_source_async_textures_set_linear_alpha(source: *mut c_void, linear_alpha: bool);
    fn obs_source_async_textures_gpu_conversion(source: *const c_void) -> bool;
    fn obs_source_async_textures_width(source: *const c_void) -> u32;
    fn obs_source_async_textures_height(source: *const c_void) -> u32;
    fn obs_source_async_textures_set_image(tex: *mut c_void, frame: *const c_void, plane: usize);
    fn obs_source_async_textures_marker_begin();
    fn obs_source_async_textures_marker_end();
    fn obs_source_async_textures_texrender_reset(texrender: *mut c_void);
    fn obs_source_async_textures_conversion_effect() -> *mut c_void;
    fn obs_source_async_textures_technique(effect: *mut c_void, name: *const c_char)
    -> *mut c_void;
    fn obs_source_async_textures_texrender_begin(texrender: *mut c_void, cx: u32, cy: u32) -> bool;
    fn obs_source_async_textures_framebuffer_srgb() -> bool;
    fn obs_source_async_textures_enable_framebuffer_srgb(enable: bool);
    fn obs_source_async_textures_enable_blending(enable: bool);
    fn obs_source_async_textures_technique_begin(tech: *mut c_void);
    fn obs_source_async_textures_begin_pass(tech: *mut c_void, pass: usize);
    fn obs_source_async_textures_param(effect: *mut c_void, name: *const c_char) -> *mut c_void;
    fn obs_source_async_textures_set_texture(param: *mut c_void, tex: *mut c_void);
    fn obs_source_async_textures_set_float(param: *mut c_void, value: f32);
    fn obs_source_async_textures_hdr_peak_field() -> f32;
    fn obs_source_async_textures_sdr_white_level() -> f32;
    fn obs_source_async_textures_hlg_exponent(hlg_peak_level: f32) -> f32;
    fn obs_source_async_textures_hdr_peak_level() -> f32;
    fn obs_source_async_textures_set_vec4(param: *mut c_void, value: *const f32);
    fn obs_source_async_textures_set_range_min(param: *mut c_void, frame: *const c_void);
    fn obs_source_async_textures_set_range_max(param: *mut c_void, frame: *const c_void);
    fn obs_source_async_textures_draw(mode: c_int, start: u32, count: u32);
    fn obs_source_async_textures_end_pass(tech: *mut c_void);
    fn obs_source_async_textures_technique_end(tech: *mut c_void);
    fn obs_source_async_textures_texrender_end(texrender: *mut c_void);
}

/// The caller's live source.
#[derive(Clone, Copy)]
struct Source(*mut c_void);

/// The caller's live frame.
#[derive(Clone, Copy)]
struct Frame(*const c_void);

/// The caller's `gs_texture_t *tex[MAX_AV_PLANES]`.
#[derive(Clone, Copy)]
struct Textures(*const *mut c_void);

/// A non-null `gs_texture_t *`.
#[derive(Clone, Copy)]
struct Texture(NonNull<c_void>);

/// A non-null `gs_texrender_t *`.
#[derive(Clone, Copy)]
struct Texrender(NonNull<c_void>);

/// `gs_effect_t *`, NULL included.
#[derive(Clone, Copy)]
struct Effect(*mut c_void);

/// `gs_technique_t *`, NULL included.
#[derive(Clone, Copy)]
struct Tech(*mut c_void);

/// `gs_eparam_t *`, NULL included.
#[derive(Clone, Copy)]
struct EffectParam(*mut c_void);

/// The live libobs source and frame the caller hands over.
struct Libobs;

// SAFETY (every method): `source` and `frame` are the caller's live,
// non-null source and frame, `textures` the caller's array of
// MAX_AV_PLANES textures, uploaded in the graphics context; the effect,
// technique, param, texture and texrender are the ones the adapters or the
// caller gave, as the core passes them back.
impl Host for Libobs {
    type Source = Source;
    type Frame = Frame;
    type Textures = Textures;
    type Texture = Texture;
    type Texrender = Texrender;
    type Effect = Effect;
    type Technique = Tech;
    type Param = EffectParam;
    fn frame_flip(&self, frame: Frame) -> bool {
        // SAFETY: a live frame.
        unsafe { obs_source_async_textures_frame_flip(frame.0) }
    }
    fn frame_flags(&self, frame: Frame) -> u8 {
        // SAFETY: a live frame.
        unsafe { obs_source_async_textures_frame_flags(frame.0) }
    }
    fn frame_format(&self, frame: Frame) -> i32 {
        // SAFETY: a live frame.
        unsafe { obs_source_async_textures_frame_format(frame.0) }
    }
    fn frame_full_range(&self, frame: Frame) -> bool {
        // SAFETY: a live frame.
        unsafe { obs_source_async_textures_frame_full_range(frame.0) }
    }
    fn frame_trc(&self, frame: Frame) -> u8 {
        // SAFETY: a live frame.
        unsafe { obs_source_async_textures_frame_trc(frame.0) }
    }
    fn frame_max_luminance(&self, frame: Frame) -> u16 {
        // SAFETY: a live frame.
        unsafe { obs_source_async_textures_frame_max_luminance(frame.0) }
    }
    fn frame_color_row(&self, frame: Frame, row: usize) -> [f32; 4] {
        let mut out = [0.0_f32; 4];
        // SAFETY: a live frame, a row of 0 to 2 and room for four floats.
        unsafe { obs_source_async_textures_frame_color_row(frame.0, row, out.as_mut_ptr()) };
        out
    }
    fn set_async_flip(&self, source: Source, flip: bool) {
        // SAFETY: a live source.
        unsafe { obs_source_async_textures_set_flip(source.0, flip) }
    }
    fn set_async_linear_alpha(&self, source: Source, linear_alpha: bool) {
        // SAFETY: a live source.
        unsafe { obs_source_async_textures_set_linear_alpha(source.0, linear_alpha) }
    }
    fn async_gpu_conversion(&self, source: Source) -> bool {
        // SAFETY: a live source.
        unsafe { obs_source_async_textures_gpu_conversion(source.0) }
    }
    fn async_width(&self, source: Source) -> u32 {
        // SAFETY: a live source.
        unsafe { obs_source_async_textures_width(source.0) }
    }
    fn async_height(&self, source: Source) -> u32 {
        // SAFETY: a live source.
        unsafe { obs_source_async_textures_height(source.0) }
    }
    fn texture(&self, textures: Textures, plane: usize) -> Option<Texture> {
        if plane >= MAX_AV_PLANES {
            return None;
        }
        // SAFETY: the caller's array holds MAX_AV_PLANES pointers and plane
        // is below that.
        NonNull::new(unsafe { ptr::read(textures.0.wrapping_add(plane)) }).map(Texture)
    }
    fn set_image(&self, tex: Option<Texture>, frame: Frame, plane: usize) {
        let tex = tex.map_or(ptr::null_mut(), |t| t.0.as_ptr());
        // SAFETY: a texture the array gave (or NULL, as the C passes it), a
        // live frame and a plane below MAX_AV_PLANES.
        unsafe { obs_source_async_textures_set_image(tex, frame.0, plane) }
    }
    fn marker_begin(&self) {
        // SAFETY: in the graphics context.
        unsafe { obs_source_async_textures_marker_begin() }
    }
    fn marker_end(&self) {
        // SAFETY: after the core's begin.
        unsafe { obs_source_async_textures_marker_end() }
    }
    fn texrender_reset(&self, texrender: Texrender) {
        // SAFETY: the caller's texrender.
        unsafe { obs_source_async_textures_texrender_reset(texrender.0.as_ptr()) }
    }
    fn conversion_effect(&self) -> Effect {
        // SAFETY: libobs is up while a source uploads.
        Effect(unsafe { obs_source_async_textures_conversion_effect() })
    }
    fn technique(&self, effect: Effect, name: Option<&'static CStr>) -> Tech {
        let name = name.map_or(ptr::null(), CStr::as_ptr);
        // SAFETY: the conversion effect and a NUL-terminated name or NULL,
        // as the C passes the plan's.
        Tech(unsafe { obs_source_async_textures_technique(effect.0, name) })
    }
    fn texrender_begin(&self, texrender: Texrender, cx: u32, cy: u32) -> bool {
        // SAFETY: the caller's texrender, in the graphics context.
        unsafe { obs_source_async_textures_texrender_begin(texrender.0.as_ptr(), cx, cy) }
    }
    fn framebuffer_srgb_enabled(&self) -> bool {
        // SAFETY: in the graphics context.
        unsafe { obs_source_async_textures_framebuffer_srgb() }
    }
    fn enable_framebuffer_srgb(&self, enable: bool) {
        // SAFETY: in the graphics context.
        unsafe { obs_source_async_textures_enable_framebuffer_srgb(enable) }
    }
    fn enable_blending(&self, enable: bool) {
        // SAFETY: in the graphics context.
        unsafe { obs_source_async_textures_enable_blending(enable) }
    }
    fn technique_begin(&self, tech: Tech) {
        // SAFETY: the technique the lookup gave, NULL included (checked
        // there).
        unsafe { obs_source_async_textures_technique_begin(tech.0) }
    }
    fn technique_begin_pass(&self, tech: Tech, pass: usize) {
        // SAFETY: the technique the lookup gave, NULL included.
        unsafe { obs_source_async_textures_begin_pass(tech.0, pass) }
    }
    fn param(&self, effect: Effect, param: Param) -> EffectParam {
        let name: &CStr = param.name();
        // SAFETY: the conversion effect and a NUL-terminated name.
        EffectParam(unsafe { obs_source_async_textures_param(effect.0, name.as_ptr()) })
    }
    fn set_texture(&self, param: EffectParam, tex: Texture) {
        // SAFETY: the param the lookup gave and a live texture.
        unsafe { obs_source_async_textures_set_texture(param.0, tex.0.as_ptr()) }
    }
    fn set_float(&self, param: EffectParam, value: f32) {
        // SAFETY: the param the lookup gave, NULL included (checked there).
        unsafe { obs_source_async_textures_set_float(param.0, value) }
    }
    fn hdr_nominal_peak_level_field(&self) -> f32 {
        // SAFETY: libobs is up while a source uploads.
        unsafe { obs_source_async_textures_hdr_peak_field() }
    }
    fn sdr_white_level(&self) -> f32 {
        // SAFETY: libobs is up while a source uploads.
        unsafe { obs_source_async_textures_sdr_white_level() }
    }
    fn hlg_exponent(&self, hlg_peak_level: f32) -> f32 {
        // SAFETY: no pointers.
        unsafe { obs_source_async_textures_hlg_exponent(hlg_peak_level) }
    }
    fn hdr_nominal_peak_level(&self) -> f32 {
        // SAFETY: libobs is up while a source uploads.
        unsafe { obs_source_async_textures_hdr_peak_level() }
    }
    fn set_vec4(&self, param: EffectParam, value: [f32; 4]) {
        // SAFETY: the param the lookup gave and four floats.
        unsafe { obs_source_async_textures_set_vec4(param.0, value.as_ptr()) }
    }
    fn set_range_min(&self, param: EffectParam, frame: Frame) {
        // SAFETY: the param the lookup gave and a live frame.
        unsafe { obs_source_async_textures_set_range_min(param.0, frame.0) }
    }
    fn set_range_max(&self, param: EffectParam, frame: Frame) {
        // SAFETY: the param the lookup gave and a live frame.
        unsafe { obs_source_async_textures_set_range_max(param.0, frame.0) }
    }
    fn draw(&self, mode: i32, start: u32, count: u32) {
        // SAFETY: inside the technique's pass; a gs_draw_mode value.
        unsafe { obs_source_async_textures_draw(mode, start, count) }
    }
    fn technique_end_pass(&self, tech: Tech) {
        // SAFETY: the technique whose pass the core began.
        unsafe { obs_source_async_textures_end_pass(tech.0) }
    }
    fn technique_end(&self, tech: Tech) {
        // SAFETY: the technique the core began.
        unsafe { obs_source_async_textures_technique_end(tech.0) }
    }
    fn texrender_end(&self, texrender: Texrender) {
        // SAFETY: the texrender the core began.
        unsafe { obs_source_async_textures_texrender_end(texrender.0.as_ptr()) }
    }
}

/// `update_async_textures(source, frame, tex, texrender)`.
///
/// # Safety
/// `source` and `frame` are a live async source and frame, `tex` an array
/// of `MAX_AV_PLANES` texture pointers (NULL ones included) and `texrender`
/// the source's texrender or NULL, uploaded in the graphics context.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn update_async_textures(
    source: *mut c_void,
    frame: *const c_void,
    tex: *const *mut c_void,
    texrender: *mut c_void,
) -> bool {
    async_textures::update_async_textures(
        &Libobs,
        Source(source),
        Frame(frame),
        Textures(tex),
        NonNull::new(texrender).map(Texrender),
    )
}

/// `update_async_texture(source, frame, tex, texrender)`: `tex` and seven
/// NULLs.
///
/// # Safety
/// As for [`update_async_textures`], with `tex` one texture or NULL.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn update_async_texture(
    source: *mut c_void,
    frame: *const c_void,
    tex: *mut c_void,
    texrender: *mut c_void,
) -> bool {
    let mut textures = [ptr::null_mut(); MAX_AV_PLANES];
    if let Some(first) = textures.first_mut() {
        *first = tex;
    }
    async_textures::update_async_texture(
        &Libobs,
        Source(source),
        Frame(frame),
        Textures(textures.as_ptr()),
        NonNull::new(texrender).map(Texrender),
    )
}
