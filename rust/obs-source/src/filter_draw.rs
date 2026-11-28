//! `render_filter_bypass()` and `render_filter_tex()`
//! (`libobs/obs-source-filter-draw.c.h`): the two draws an effect filter's
//! `obs_source_process_filter_end()` / `_tech_end()` ends with, reached
//! through their hidden wrappers `obs_source_process_filter_end_render_bypass()`
//! and `obs_source_process_filter_end_render_tex()`.
//!
//! The bypass draws the filter's target straight through each pass of the
//! effect's technique; the texture draw sets the filter's rendered texture
//! as the effect's `"image"` (sRGB-aware when linear sRGB is on) and draws
//! it as a sprite in each pass, with framebuffer sRGB following linear sRGB
//! for the draw and put back after. Every graphics call stays C and is
//! reached through [`FilterDraw`], one call per method.
#![deny(
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing,
    clippy::as_conversions,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unimplemented,
    clippy::unreachable
)]

/// What the draws call, each method one C call.
pub trait FilterDraw {
    /// The filter's target as the C passes it (passed through unread).
    type Source: Copy;
    /// The filter's effect as the C passes it (may be NULL).
    type Effect: Copy;
    /// A technique name as the C passes it (passed through unread).
    type Name: Copy;
    /// A `gs_technique_t *` (NULL for an unknown technique).
    type Technique: Copy;
    /// A `gs_eparam_t *` (NULL without an `"image"` parameter).
    type Param: Copy;
    /// A `gs_texture_t *` as the C passes it.
    type Texture: Copy;

    /// `gs_effect_get_technique(effect, name)`.
    fn technique(&mut self, effect: Self::Effect, name: Self::Name) -> Self::Technique;
    /// `gs_effect_get_param_by_name(effect, "image")`.
    fn image_param(&mut self, effect: Self::Effect) -> Self::Param;
    /// `gs_get_linear_srgb()`.
    fn linear_srgb(&mut self) -> bool;
    /// `gs_framebuffer_srgb_enabled()`.
    fn framebuffer_srgb_enabled(&mut self) -> bool;
    /// `gs_enable_framebuffer_srgb(enable)`.
    fn enable_framebuffer_srgb(&mut self, enable: bool);
    /// `gs_effect_set_texture_srgb(param, tex)`.
    fn set_texture_srgb(&mut self, param: Self::Param, tex: Self::Texture);
    /// `gs_effect_set_texture(param, tex)`.
    fn set_texture(&mut self, param: Self::Param, tex: Self::Texture);
    /// `gs_technique_begin(tech)`: the number of passes.
    fn technique_begin(&mut self, tech: Self::Technique) -> usize;
    /// `gs_technique_begin_pass(tech, pass)` (its result is not used).
    fn begin_pass(&mut self, tech: Self::Technique, pass: usize);
    /// `obs_source_video_render(target)`.
    fn video_render(&mut self, target: Self::Source);
    /// `gs_draw_sprite(tex, flip, width, height)`.
    fn draw_sprite(&mut self, tex: Self::Texture, flip: u32, width: u32, height: u32);
    /// `gs_technique_end_pass(tech)`.
    fn end_pass(&mut self, tech: Self::Technique);
    /// `gs_technique_end(tech)`.
    fn technique_end(&mut self, tech: Self::Technique);
}

/// `render_filter_bypass(target, effect, tech_name)`: the technique is
/// looked up (NULL for an unknown name, still handed on) and begun once; in
/// each of its passes the target renders between the pass begin and end;
/// then the technique ends, also with no passes.
pub fn render_bypass<D: FilterDraw>(
    d: &mut D,
    target: D::Source,
    effect: D::Effect,
    tech_name: D::Name,
) {
    let tech = d.technique(effect, tech_name);
    let passes = d.technique_begin(tech);
    for pass in 0..passes {
        d.begin_pass(tech, pass);
        d.video_render(target);
        d.end_pass(tech);
    }
    d.technique_end(tech);
}

/// `render_filter_tex(tex, effect, width, height, tech_name)`: the technique
/// and the `"image"` parameter are looked up, linear sRGB read, then the
/// framebuffer's sRGB state is read and set to linear sRGB. The texture is
/// set as the image (the sRGB setter when linear), the technique is begun
/// and each pass draws the texture as an unflipped `width` x `height`
/// sprite; the technique ends and the framebuffer's sRGB state is put back.
pub fn render_tex<D: FilterDraw>(
    d: &mut D,
    tex: D::Texture,
    effect: D::Effect,
    width: u32,
    height: u32,
    tech_name: D::Name,
) {
    let tech = d.technique(effect, tech_name);
    let image = d.image_param(effect);

    let linear_srgb = d.linear_srgb();

    let previous = d.framebuffer_srgb_enabled();
    d.enable_framebuffer_srgb(linear_srgb);

    if linear_srgb {
        d.set_texture_srgb(image, tex);
    } else {
        d.set_texture(image, tex);
    }

    let passes = d.technique_begin(tech);
    for pass in 0..passes {
        d.begin_pass(tech, pass);
        d.draw_sprite(tex, 0, width, height);
        d.end_pass(tech);
    }
    d.technique_end(tech);

    d.enable_framebuffer_srgb(previous);
}
