//! Safe core of `libobs/obs-source-convert-render.c.h`: `source_render()`,
//! the draw behind `obs_source_default_render()` and
//! `obs_source_main_render()`, reached through its hidden wrapper
//! `obs_source_default_render_source_render()` (no `EXPORT`).
//!
//! [`source_render`], inside the profiler bracket: `context.data`, the
//! current colour space, the source's colour space asked with it as the one
//! preferred space, and the source's format from that space; then the
//! decisions of [`crate::draw_plan`] (convert or not, the technique, and the
//! multiplier, with the SDR white level read only when
//! [`crate::draw_plan::reads_white_level`] says so, else 1).
//!
//! - No conversion: the source's `video_render(data, effect)`, nothing else.
//! - Conversion: `color_space_texrender` destroyed and cleared when its
//!   format is not the source's, created ([`GS_ZS_NONE`]) when there is
//!   none, reset, and begun at the source's base size in the source's space.
//!   Only when that begin succeeds: blending off, the target cleared to zero
//!   ([`GS_CLEAR_COLOR`]), the ortho of the base size, `video_render`,
//!   blending on, the texrender ended; then the default effect's technique,
//!   the framebuffer sRGB flag turned on (restored after), the texrender's
//!   texture set as sRGB on `image`, the multiplier set on `multiplier`, the
//!   blend state pushed with [`GS_BLEND_ONE`] / [`GS_BLEND_INVSRCALPHA`],
//!   one sprite per pass of the technique, and the blend state popped.
//!
//! Like the C, `color_space_texrender` is read again for every call that
//! takes it (the check, the format, the destroy, the reset, the begin, the
//! end and the texture), and `info.video_render` is read when it is called. Every
//! decision is [`crate::draw_plan`]; the fields, the profiler, the colour
//! space query, the base size and every graphics call stay C, reached
//! through the [`Host`] trait one access at a time.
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

use crate::draw_plan::{self, Technique};

/// `GS_BLEND_ONE`.
pub const GS_BLEND_ONE: i32 = 1;
/// `GS_BLEND_INVSRCALPHA`.
pub const GS_BLEND_INVSRCALPHA: i32 = 5;
/// `GS_ZS_NONE`.
pub const GS_ZS_NONE: i32 = 0;
/// `GS_CLEAR_COLOR`.
pub const GS_CLEAR_COLOR: u32 = 1 << 0;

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

/// The source's fields, the profiler, the colour space query, the base
/// size and the graphics calls the draw makes, in the C's terms.
pub trait Host {
    /// A live, non-null source.
    type Source: Copy;
    /// `context.data`, NULL included.
    type Data: Copy;
    /// A `gs_effect_t *`, NULL included.
    type Effect: Copy;
    /// A `gs_technique_t *` as the lookup gives it, NULL included.
    type Technique: Copy;
    /// A `gs_eparam_t *` as the lookup gives it, NULL included.
    type Param: Copy;
    /// A `gs_texture_t *` as the texrender gives it, NULL included.
    type Texture: Copy;
    /// A non-null `gs_texrender_t *`.
    type Texrender: Copy;
    /// The `gs_timer_t *` the profiler's begin left.
    type Timer: Copy;

    /// `gs_timer_t *timer = NULL;` and
    /// `source_profiler_source_render_begin(&timer)`: the start and the
    /// timer.
    fn render_begin(&self) -> (u64, Self::Timer);
    /// `source_profiler_source_render_end(source, start, timer)`.
    fn render_end(&self, source: Self::Source, start: u64, timer: Self::Timer);
    /// `source->context.data`.
    fn data(&self, source: Self::Source) -> Self::Data;
    /// `gs_get_color_space()`, as `int`.
    fn color_space(&self) -> i32;
    /// `obs_source_get_color_space(source, 1, &current)`, as `int`.
    fn source_color_space(&self, source: Self::Source, current: i32) -> i32;
    /// `gs_get_format_from_space(space)`, as `int`.
    fn format_from_space(&self, space: i32) -> i32;
    /// `obs_get_video_sdr_white_level()`.
    fn sdr_white_level(&self) -> f32;
    /// `source->color_space_texrender`; `None` is NULL.
    fn texrender(&self, source: Self::Source) -> Option<Self::Texrender>;
    /// `source->color_space_texrender = texrender`.
    fn set_texrender(&self, source: Self::Source, texrender: Option<Self::Texrender>);
    /// `gs_texrender_get_format(texrender)`, as `int`, NULL included.
    fn texrender_format(&self, texrender: Option<Self::Texrender>) -> i32;
    /// `gs_texrender_destroy(texrender)`, NULL included.
    fn texrender_destroy(&self, texrender: Option<Self::Texrender>);
    /// `gs_texrender_create(format, zsformat)`; `None` is NULL.
    fn texrender_create(&self, format: i32, zsformat: i32) -> Option<Self::Texrender>;
    /// `gs_texrender_reset(texrender)`, NULL included.
    fn texrender_reset(&self, texrender: Option<Self::Texrender>);
    /// `obs_source_base_width(source)`.
    fn base_width(&self, source: Self::Source) -> u32;
    /// `obs_source_base_height(source)`.
    fn base_height(&self, source: Self::Source) -> u32;
    /// `gs_texrender_begin_with_color_space(texrender, cx, cy, space)`,
    /// NULL included.
    fn texrender_begin(
        &self,
        texrender: Option<Self::Texrender>,
        cx: u32,
        cy: u32,
        space: i32,
    ) -> bool;
    /// `gs_enable_blending(enable)`.
    fn enable_blending(&self, enable: bool);
    /// `gs_clear(flags, &color, depth, stencil)`.
    fn clear(&self, flags: u32, color: [f32; 4], depth: f32, stencil: u8);
    /// `gs_ortho(left, right, top, bottom, znear, zfar)`.
    fn ortho(&self, left: f32, right: f32, top: f32, bottom: f32, znear: f32, zfar: f32);
    /// `source->info.video_render(data, effect)`, the field read here.
    fn video_render(&self, source: Self::Source, data: Self::Data, effect: Self::Effect);
    /// `gs_texrender_end(texrender)`, NULL included.
    fn texrender_end(&self, texrender: Option<Self::Texrender>);
    /// `obs->video.default_effect`.
    fn default_effect(&self) -> Self::Effect;
    /// `gs_effect_get_technique(effect,
    /// obs_source_draw_technique_name(technique))`.
    fn technique(&self, effect: Self::Effect, technique: Technique) -> Self::Technique;
    /// `gs_framebuffer_srgb_enabled()`.
    fn framebuffer_srgb_enabled(&self) -> bool;
    /// `gs_enable_framebuffer_srgb(enable)`.
    fn enable_framebuffer_srgb(&self, enable: bool);
    /// `gs_texrender_get_texture(texrender)`, NULL included.
    fn texrender_texture(&self, texrender: Option<Self::Texrender>) -> Self::Texture;
    /// `gs_effect_get_param_by_name(effect, param.name())`.
    fn param(&self, effect: Self::Effect, param: Param) -> Self::Param;
    /// `gs_effect_set_texture_srgb(param, tex)`.
    fn set_texture_srgb(&self, param: Self::Param, tex: Self::Texture);
    /// `gs_effect_set_float(param, value)`.
    fn set_float(&self, param: Self::Param, value: f32);
    /// `gs_blend_state_push()`.
    fn blend_state_push(&self);
    /// `gs_blend_function(src, dest)`, each a `gs_blend_type`.
    fn blend_function(&self, src: i32, dest: i32);
    /// `gs_technique_begin(tech)`: the pass count.
    fn technique_begin(&self, tech: Self::Technique) -> usize;
    /// `gs_technique_begin_pass(tech, pass)` (the result is not looked
    /// at).
    fn technique_begin_pass(&self, tech: Self::Technique, pass: usize);
    /// `gs_draw_sprite(tex, flip, width, height)`.
    fn draw_sprite(&self, tex: Self::Texture, flip: u32, width: u32, height: u32);
    /// `gs_technique_end_pass(tech)`.
    fn technique_end_pass(&self, tech: Self::Technique);
    /// `gs_technique_end(tech)`.
    fn technique_end(&self, tech: Self::Technique);
    /// `gs_blend_state_pop()`.
    fn blend_state_pop(&self);
}

/// `(float)size`: the nearest `f32`, as the C's conversion of a
/// `uint32_t`.
#[allow(clippy::as_conversions)]
pub fn size_f32(size: u32) -> f32 {
    size as f32
}

/// `source_render(source, effect)`.
pub fn source_render<H: Host>(host: &H, source: H::Source, effect: H::Effect) {
    let (start, timer) = host.render_begin();

    let data = host.data(source);
    let current_space = host.color_space();
    let source_space = host.source_color_space(source, current_space);

    let format = host.format_from_space(source_space);
    let convert = draw_plan::convert(source_space, current_space);
    let technique = draw_plan::technique(source_space, current_space, false);
    let multiplier = if draw_plan::reads_white_level(source_space, current_space) {
        draw_plan::multiplier(source_space, current_space, host.sdr_white_level())
    } else {
        1.0
    };

    if convert {
        if host.texrender(source).is_some()
            && host.texrender_format(host.texrender(source)) != format
        {
            host.texrender_destroy(host.texrender(source));
            host.set_texrender(source, None);
        }

        if host.texrender(source).is_none() {
            host.set_texrender(source, host.texrender_create(format, GS_ZS_NONE));
        }

        host.texrender_reset(host.texrender(source));
        let cx = host.base_width(source);
        let cy = host.base_height(source);
        if host.texrender_begin(host.texrender(source), cx, cy, source_space) {
            host.enable_blending(false);

            host.clear(GS_CLEAR_COLOR, [0.0; 4], 0.0, 0);
            host.ortho(0.0, size_f32(cx), 0.0, size_f32(cy), -100.0, 100.0);

            host.video_render(source, data, effect);

            host.enable_blending(true);

            host.texrender_end(host.texrender(source));

            let default_effect = host.default_effect();
            let tech = host.technique(default_effect, technique);

            let previous = host.framebuffer_srgb_enabled();
            host.enable_framebuffer_srgb(true);

            let tex = host.texrender_texture(host.texrender(source));
            host.set_texture_srgb(host.param(default_effect, Param::Image), tex);
            host.set_float(host.param(default_effect, Param::Multiplier), multiplier);

            host.blend_state_push();
            host.blend_function(GS_BLEND_ONE, GS_BLEND_INVSRCALPHA);

            let passes = host.technique_begin(tech);
            for pass in 0..passes {
                host.technique_begin_pass(tech, pass);
                host.draw_sprite(tex, 0, 0, 0);
                host.technique_end_pass(tech);
            }
            host.technique_end(tech);

            host.blend_state_pop();

            host.enable_framebuffer_srgb(previous);
        }
    } else {
        host.video_render(source, data, effect);
    }
    host.render_end(source, start, timer);
}
