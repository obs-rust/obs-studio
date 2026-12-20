//! `render_item_texture()` of `obs-scenes-item-texture.c.h`, with the two
//! lookups only it uses, `render_effect()` and `render_technique_name()`
//! (#7308). `render_item()` calls it on the graphics thread, under the
//! scene's video lock, for an item drawn through its own texrender.
//!
//! The draw reads the item's texrender texture and stops when there is
//! none. Otherwise, inside the `render_item_texture` debug marker, it reads
//! the texture's width, then its height, and picks the effect for the plan's
//! effect id (bilinear low-res, bicubic, Lanczos, area; anything else the
//! default effect). With the plan's point sampler flag it sets the point
//! sampler as the next sampler of the effect's `image` parameter (asked for
//! even when the effect has none); with the base dimension flag it sets
//! `base_dimension` to the texture's size and `base_dimension_i` to its
//! reciprocal, each only when the effect has it. It names the technique for
//! the plan's technique id (`Draw` for an id outside the table), sets
//! `multiplier` to the plan's multiplier when the effect has it, pushes the
//! blend state, applies the factors and the operation of the plan's row of
//! the blend table, draws the texture once per pass of the technique, and
//! pops the blend state.
//!
//! The safe core decides the order and the branches; C keeps the item's
//! texrender, `obs->video`'s effects and point sampler, the blend table
//! read and every `gs_*` call behind [`ItemTexture`]. No intentional
//! differences.

use core::ffi::CStr;

/// The `obs->video` effect `render_effect()` picks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EffectSlot {
    /// `default_effect`, for `OBS_SCENE_RENDER_EFFECT_DEFAULT` and any id
    /// outside the enum.
    Default,
    /// `bilinear_lowres_effect`.
    BilinearLowres,
    /// `bicubic_effect`.
    Bicubic,
    /// `lanczos_effect`.
    Lanczos,
    /// `area_effect`.
    Area,
}

/// `render_effect(effect)`: the `obs->video` effect for an
/// `enum obs_scene_render_effect_id`.
#[must_use]
pub fn effect_slot(effect: i32) -> EffectSlot {
    match effect {
        1 => EffectSlot::BilinearLowres,
        2 => EffectSlot::Bicubic,
        3 => EffectSlot::Lanczos,
        4 => EffectSlot::Area,
        _ => EffectSlot::Default,
    }
}

/// `render_technique_name(tech)`: the technique for an
/// `enum obs_scene_render_technique_id`, `Draw` for an id outside it.
#[must_use]
pub fn technique_name(tech: i32) -> &'static CStr {
    match tech {
        1 => c"DrawMultiply",
        2 => c"DrawTonemap",
        3 => c"DrawMultiplyTonemap",
        4 => c"DrawUpscale",
        5 => c"DrawUpscaleMultiply",
        6 => c"DrawUpscaleTonemap",
        7 => c"DrawUpscaleMultiplyTonemap",
        _ => c"Draw",
    }
}

/// The fields of `struct obs_scene_render_item_plan` the draw reads.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Plan {
    /// `plan->effect.effect`, an `enum obs_scene_render_effect_id`.
    pub effect: i32,
    /// `plan->effect.point_sampler`.
    pub point_sampler: bool,
    /// `plan->effect.base_dimension`.
    pub base_dimension: bool,
    /// `plan->technique`, an `enum obs_scene_render_technique_id`.
    pub technique: i32,
    /// `plan->multiplier`.
    pub multiplier: f32,
    /// `plan->blend_row`, the row of `obs_blend_mode_params`.
    pub blend_row: i32,
}

/// One row of `obs_blend_mode_params`, as `enum gs_blend_type` and
/// `enum gs_blend_op_type` values.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BlendRow {
    pub src_color: i32,
    pub dst_color: i32,
    pub src_alpha: i32,
    pub dst_alpha: i32,
    pub op: i32,
}

/// The item's texrender, `obs->video` and the graphics calls of the draw.
pub trait ItemTexture {
    /// A texture.
    type Texture: Copy;
    /// An effect.
    type Effect: Copy;
    /// An effect parameter.
    type Param: Copy;

    /// `gs_texrender_get_texture(item->item_render)`, `None` for NULL.
    fn texture(&mut self) -> Option<Self::Texture>;
    /// `GS_DEBUG_MARKER_BEGIN(GS_DEBUG_COLOR_ITEM_TEXTURE,
    /// "render_item_texture")`.
    fn marker_begin(&mut self);
    /// `GS_DEBUG_MARKER_END()`.
    fn marker_end(&mut self);
    /// `gs_texture_get_width(tex)`.
    fn width(&mut self, tex: Self::Texture) -> u32;
    /// `gs_texture_get_height(tex)`.
    fn height(&mut self, tex: Self::Texture) -> u32;
    /// The `obs->video` effect in `slot`.
    fn effect(&mut self, slot: EffectSlot) -> Self::Effect;
    /// `gs_effect_get_param_by_name(effect, name)`, `None` for NULL.
    fn param(&mut self, effect: Self::Effect, name: &'static CStr) -> Option<Self::Param>;
    /// `gs_effect_set_next_sampler(image, obs->video.point_sampler)`, with
    /// NULL for `None`.
    fn set_point_sampler(&mut self, image: Option<Self::Param>);
    /// `gs_effect_set_vec2(param, &(struct vec2){x, y})`.
    fn set_vec2(&mut self, param: Self::Param, x: f32, y: f32);
    /// `gs_effect_set_float(param, value)`.
    fn set_float(&mut self, param: Self::Param, value: f32);
    /// `gs_blend_state_push()`.
    fn blend_push(&mut self);
    /// `obs_blend_mode_params[row]`, read unchecked as the original does.
    fn blend_row(&mut self, row: i32) -> BlendRow;
    /// `gs_blend_function_separate(src_color, dst_color, src_alpha,
    /// dst_alpha)`.
    fn blend_function_separate(
        &mut self,
        src_color: i32,
        dst_color: i32,
        src_alpha: i32,
        dst_alpha: i32,
    );
    /// `gs_blend_op(op)`.
    fn blend_op(&mut self, op: i32);
    /// `gs_effect_loop(effect, technique)`.
    fn effect_loop(&mut self, effect: Self::Effect, technique: &'static CStr) -> bool;
    /// `obs_source_draw(tex, 0, 0, 0, 0, 0)`.
    fn draw(&mut self, tex: Self::Texture);
    /// `gs_blend_state_pop()`.
    fn blend_pop(&mut self);
}

/// `render_item_texture(item, plan)`.
pub fn item_texture<T: ItemTexture>(t: &mut T, plan: &Plan) {
    let Some(tex) = t.texture() else {
        return;
    };

    t.marker_begin();

    let cx = t.width(tex);
    let cy = t.height(tex);

    let effect = t.effect(effect_slot(plan.effect));

    if plan.point_sampler {
        let image = t.param(effect, c"image");
        t.set_point_sampler(image);
    }

    if plan.base_dimension {
        if let Some(scale) = t.param(effect, c"base_dimension") {
            t.set_vec2(scale, cx as f32, cy as f32);
        }
        if let Some(scale_i) = t.param(effect, c"base_dimension_i") {
            t.set_vec2(scale_i, 1.0 / cx as f32, 1.0 / cy as f32);
        }
    }

    let technique = technique_name(plan.technique);

    if let Some(multiplier) = t.param(effect, c"multiplier") {
        t.set_float(multiplier, plan.multiplier);
    }

    t.blend_push();

    // The row: obs_scene_render_blend_row(), Normal for a mode outside the
    // table (#6770).
    let row = t.blend_row(plan.blend_row);
    t.blend_function_separate(row.src_color, row.dst_color, row.src_alpha, row.dst_alpha);
    t.blend_op(row.op);

    while t.effect_loop(effect, technique) {
        t.draw(tex);
    }

    t.blend_pop();

    t.marker_end();
}
