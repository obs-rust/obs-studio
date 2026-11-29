//! Safe core of `libobs/obs-source-async-render.c.h`: what
//! `source_render_video()` and `obs_source_skip_video_filter()` run to draw
//! the frame of an async source, the hidden
//! `obs_source_render_async_video()` (declared in `obs-source.c.h` without
//! `EXPORT`), and its two steps.
//!
//! - [`render_async_video`]: only when the first texture is set,
//!   `async_active` is true and `async_textures_stale` is false (both
//!   atomic loads, in that order, each only when the one before passed).
//!   Inside the profiler bracket: the source's colour space from
//!   `async_format` and `async_trc`, the default effect, the current
//!   space, `gs_get_linear_srgb()`, `async_linear_alpha`, the decisions of
//!   [`crate::draw_plan`] (the SDR white level read only when
//!   [`crate::draw_plan::reads_white_level`] says so, else the multiplier is
//!   1), `gs_set_linear_srgb()` (restored at the end), the technique, the
//!   `multiplier` param set, technique and pass 0 begun; with a non-zero
//!   `async_rotation`, the matrix pushed and [`rotate_async_video`]; with
//!   non-linear alpha, the blend state pushed and [`GS_BLEND_ONE`] /
//!   [`GS_BLEND_INVSRCALPHA`]; [`draw_texture`]; then the pops and ends in
//!   reverse.
//! - [`rotate_async_video`]: `async_width` and `async_height` into
//!   [`crate::draw_plan::rotation_x`], then again into
//!   [`crate::draw_plan::rotation_y`]; the translate, then the turn about -z
//!   by the rotation in radians (`RAD((float)rotation)`, one `f32`
//!   multiply).
//! - [`draw_texture`] (`obs_source_draw_texture()`): the first texture,
//!   replaced by the texrender's texture when there is a texrender;
//!   nothing when that is NULL. The `image` param, `gs_get_linear_srgb()`,
//!   the framebuffer sRGB flag set to it (restored after), the texture set
//!   as sRGB when it is on, and the sprite drawn at its own size,
//!   [`GS_FLIP_V`] when `async_flip`.
//!
//! Every decision is [`crate::draw_plan`]. The fields, the profiler, the
//! effect and every graphics call stay C, reached through the [`Host`]
//! trait one access at a time.
//!
//! No intentional differences from C.

#![deny(
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing,
    clippy::as_conversions,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::todo,
    clippy::unimplemented,
    clippy::unreachable
)]

use core::ffi::c_long;

use crate::draw_plan::{self, Technique};

/// `GS_BLEND_ONE`.
pub const GS_BLEND_ONE: i32 = 1;
/// `GS_BLEND_INVSRCALPHA`.
pub const GS_BLEND_INVSRCALPHA: i32 = 5;
/// `GS_FLIP_V`.
pub const GS_FLIP_V: u32 = 1 << 1;

/// The `RAD()` factor of `math-defs.h`, as the C's `float` literal.
#[allow(clippy::excessive_precision)]
pub const RAD_PER_DEGREE: f32 = 0.017_453_292_519_943_295_769_236_907_684_8;

/// The default effect's params the draw sets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Param {
    /// `"image"`.
    Image,
    /// `"multiplier"`.
    Multiplier,
}

impl Param {
    /// The param's name in `default.effect`.
    pub const fn name(self) -> &'static core::ffi::CStr {
        match self {
            Param::Image => c"image",
            Param::Multiplier => c"multiplier",
        }
    }
}

/// The source's fields, the profiler, the effect and the graphics calls
/// the draw makes, in the C's terms.
pub trait Host {
    /// A live, non-null source.
    type Source: Copy;
    /// A `gs_effect_t *` as `obs_get_base_effect()` gives it.
    type Effect: Copy;
    /// A `gs_technique_t *` as the lookup gives it, NULL included.
    type Technique: Copy;
    /// A `gs_eparam_t *` as the lookup gives it, NULL included.
    type Param: Copy;
    /// A non-null `gs_texture_t *`.
    type Texture: Copy;
    /// A non-null `gs_texrender_t *`.
    type Texrender: Copy;
    /// The `gs_timer_t *` the profiler's begin left.
    type Timer: Copy;

    /// `source->async_textures[0]`; `None` is NULL.
    fn first_texture(&self, source: Self::Source) -> Option<Self::Texture>;
    /// `os_atomic_load_bool(&source->async_active)`.
    fn async_active(&self, source: Self::Source) -> bool;
    /// `os_atomic_load_bool(&source->async_textures_stale)`.
    fn async_textures_stale(&self, source: Self::Source) -> bool;
    /// `gs_timer_t *timer = NULL;` and
    /// `source_profiler_source_render_begin(&timer)`: the start and the
    /// timer.
    fn render_begin(&self) -> (u64, Self::Timer);
    /// `source_profiler_source_render_end(source, start, timer)`.
    fn render_end(&self, source: Self::Source, start: u64, timer: Self::Timer);
    /// `convert_video_space(source->async_format, source->async_trc)`, as
    /// `int`.
    fn source_space(&self, source: Self::Source) -> i32;
    /// `obs_get_base_effect(OBS_EFFECT_DEFAULT)`.
    fn default_effect(&self) -> Self::Effect;
    /// `gs_get_color_space()`, as `int`.
    fn color_space(&self) -> i32;
    /// `gs_get_linear_srgb()`.
    fn linear_srgb(&self) -> bool;
    /// `source->async_linear_alpha`.
    fn async_linear_alpha(&self, source: Self::Source) -> bool;
    /// `obs_get_video_sdr_white_level()`.
    fn sdr_white_level(&self) -> f32;
    /// `gs_set_linear_srgb(linear_srgb)`: the previous value.
    fn set_linear_srgb(&self, linear_srgb: bool) -> bool;
    /// `gs_effect_get_technique(effect,
    /// obs_source_draw_technique_name(technique))`.
    fn technique(&self, effect: Self::Effect, technique: Technique) -> Self::Technique;
    /// `gs_effect_get_param_by_name(effect, param.name())`.
    fn param(&self, effect: Self::Effect, param: Param) -> Self::Param;
    /// `gs_effect_set_float(param, value)`.
    fn set_float(&self, param: Self::Param, value: f32);
    /// `gs_technique_begin(tech)` (the pass count is not looked at).
    fn technique_begin(&self, tech: Self::Technique);
    /// `gs_technique_begin_pass(tech, pass)` (the result is not looked
    /// at).
    fn technique_begin_pass(&self, tech: Self::Technique, pass: usize);
    /// `source->async_rotation`.
    fn async_rotation(&self, source: Self::Source) -> c_long;
    /// `gs_matrix_push()`.
    fn matrix_push(&self);
    /// `source->async_width`.
    fn async_width(&self, source: Self::Source) -> u32;
    /// `source->async_height`.
    fn async_height(&self, source: Self::Source) -> u32;
    /// `gs_matrix_translate3f(x, y, z)`.
    fn matrix_translate3f(&self, x: f32, y: f32, z: f32);
    /// `gs_matrix_rotaa4f(x, y, z, angle)`.
    fn matrix_rotaa4f(&self, x: f32, y: f32, z: f32, angle: f32);
    /// `gs_blend_state_push()`.
    fn blend_state_push(&self);
    /// `gs_blend_function(src, dest)`, each a `gs_blend_type`.
    fn blend_function(&self, src: i32, dest: i32);
    /// `source->async_texrender`; `None` is NULL.
    fn async_texrender(&self, source: Self::Source) -> Option<Self::Texrender>;
    /// `gs_texrender_get_texture(texrender)`; `None` is NULL.
    fn texrender_texture(&self, texrender: Self::Texrender) -> Option<Self::Texture>;
    /// `gs_framebuffer_srgb_enabled()`.
    fn framebuffer_srgb_enabled(&self) -> bool;
    /// `gs_enable_framebuffer_srgb(enable)`.
    fn enable_framebuffer_srgb(&self, enable: bool);
    /// `gs_effect_set_texture_srgb(param, tex)`.
    fn set_texture_srgb(&self, param: Self::Param, tex: Self::Texture);
    /// `gs_effect_set_texture(param, tex)`.
    fn set_texture(&self, param: Self::Param, tex: Self::Texture);
    /// `source->async_flip`.
    fn async_flip(&self, source: Self::Source) -> bool;
    /// `gs_draw_sprite(tex, flip, width, height)`.
    fn draw_sprite(&self, tex: Self::Texture, flip: u32, width: u32, height: u32);
    /// `gs_blend_state_pop()`.
    fn blend_state_pop(&self);
    /// `gs_matrix_pop()`.
    fn matrix_pop(&self);
    /// `gs_technique_end_pass(tech)`.
    fn technique_end_pass(&self, tech: Self::Technique);
    /// `gs_technique_end(tech)`.
    fn technique_end(&self, tech: Self::Technique);
}

/// `(float)rotation`: the nearest `f32`, as the C's conversion of a
/// `long`.
#[allow(clippy::as_conversions)]
fn rotation_f32(rotation: c_long) -> f32 {
    rotation as f32
}

/// `RAD((float)rotation)`: one `f32` multiply, as the C's.
pub fn radians(rotation: c_long) -> f32 {
    rotation_f32(rotation) * RAD_PER_DEGREE
}

/// `obs_source_render_async_video(source)`.
pub fn render_async_video<H: Host>(host: &H, source: H::Source) {
    if host.first_texture(source).is_none()
        || !host.async_active(source)
        || host.async_textures_stale(source)
    {
        return;
    }
    let (start, timer) = host.render_begin();

    let source_space = host.source_space(source);

    let effect = host.default_effect();
    let current_space = host.color_space();
    let linear_srgb = draw_plan::async_linear_srgb(source_space, current_space, host.linear_srgb());
    let nonlinear_alpha = draw_plan::async_nonlinear_alpha(
        source_space,
        linear_srgb,
        host.async_linear_alpha(source),
    );
    let technique = draw_plan::technique(source_space, current_space, nonlinear_alpha);
    let multiplier = if draw_plan::reads_white_level(source_space, current_space) {
        draw_plan::multiplier(source_space, current_space, host.sdr_white_level())
    } else {
        1.0
    };

    let previous = host.set_linear_srgb(linear_srgb);

    let tech = host.technique(effect, technique);
    let param = host.param(effect, Param::Multiplier);
    host.set_float(param, multiplier);
    host.technique_begin(tech);
    host.technique_begin_pass(tech, 0);

    let rotation = host.async_rotation(source);
    if rotation != 0 {
        host.matrix_push();
        rotate_async_video(host, source, rotation);
    }

    if nonlinear_alpha {
        host.blend_state_push();
        host.blend_function(GS_BLEND_ONE, GS_BLEND_INVSRCALPHA);
    }

    draw_texture(host, source, effect);

    if nonlinear_alpha {
        host.blend_state_pop();
    }

    if rotation != 0 {
        host.matrix_pop();
    }

    host.technique_end_pass(tech);
    host.technique_end(tech);

    host.set_linear_srgb(previous);

    host.render_end(source, start, timer);
}

/// `rotate_async_video(source, rotation)`.
pub fn rotate_async_video<H: Host>(host: &H, source: H::Source, rotation: c_long) {
    let x = draw_plan::rotation_x(
        rotation,
        host.async_width(source),
        host.async_height(source),
    );
    let y = draw_plan::rotation_y(
        rotation,
        host.async_width(source),
        host.async_height(source),
    );

    host.matrix_translate3f(x, y, 0.0);
    host.matrix_rotaa4f(0.0, 0.0, -1.0, radians(rotation));
}

/// `obs_source_draw_texture(source, effect)`.
pub fn draw_texture<H: Host>(host: &H, source: H::Source, effect: H::Effect) {
    let mut tex = host.first_texture(source);

    if let Some(texrender) = host.async_texrender(source) {
        tex = host.texrender_texture(texrender);
    }

    let Some(tex) = tex else {
        return;
    };

    let param = host.param(effect, Param::Image);

    let linear_srgb = host.linear_srgb();

    let previous = host.framebuffer_srgb_enabled();
    host.enable_framebuffer_srgb(linear_srgb);

    if linear_srgb {
        host.set_texture_srgb(param, tex);
    } else {
        host.set_texture(param, tex);
    }

    let flip = if host.async_flip(source) {
        GS_FLIP_V
    } else {
        0
    };
    host.draw_sprite(tex, flip, 0, 0);

    host.enable_framebuffer_srgb(previous);
}
