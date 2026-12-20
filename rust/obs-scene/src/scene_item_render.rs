//! `render_item()` of `obs-scenes-item-render.c.h`, with
//! `render_empty_item_transition()`, the one helper only it uses (#7313).
//! `scene_video_render()` calls it on the graphics thread, under the
//! scene's video lock, for every item it draws.
//!
//! Inside the `Item: <name>` debug marker the draw reads the current colour
//! space, the source's colour space for it (asked with the current one as
//! the only preferred space) and the texture format for that space. It
//! reads whether the item has a texrender and, only then, its format; the
//! item's user visibility; whether the show transition runs (asked only for
//! a visible item) or the hide transition runs (asked only for a hidden
//! one); then the crop, bounds crop, scale filter, blend method and type,
//! scene and group kind, output scale, the SDR white level (300 without
//! core graphics) and the draw transform, and runs the render plan
//! ([`crate::render_plan::item_plan`], #2003).
//!
//! As the plan says it destroys the texrender (Destroy, Recreate), then
//! creates one in the source's format with no depth buffer (Create,
//! Recreate). With a texrender it reads the source's width, then height,
//! and sizes the texrender ([`crate::render_plan::texrender_size`]). A
//! source with no size renders only the plan's running show or hide
//! transition, sized 0 by 0, when the item has one, and closes the marker
//! (#573). Otherwise, when the cropped size is not 0 and the texrender
//! begins in the source's space, it clears it (white for Darken, #1406,
//! transparent black otherwise), sets the ortho projection to the source's
//! size, scales by the source over the cropped size, translates by the
//! negated crop offset, renders the plan's child (a transition sized to the
//! source's width then height read again, or the source with centred
//! texture coordinates set around it) and ends the texrender.
//!
//! It then sets linear sRGB (the plan's with a texrender, on without),
//! pushes the matrix and multiplies it by the item's draw transform. With a
//! texrender it draws it ([`crate::scene_item_texture`], with the plan's
//! effect, flags, technique, multiplier and blend row); without one it
//! renders the plan's child directly, a transition sized as above, the
//! source with the plan's texture coordinate centring (computed from the
//! draw transform read again when the plan wanted a texrender none could be
//! made for) and reset after. It pops the matrix, restores the previous
//! linear sRGB state and closes the marker. The item's texrender is read
//! again at each of the three checks, as the original reads the field.
//!
//! The safe core decides the order and the branches; C keeps the item's
//! layout, the texrender, `obs->video` and every `gs_*` and `obs_source_*`
//! call behind [`ItemRender`]. An opt-in input may draw a backdrop just
//! before the transformed foreground is composited (#7398).

use crate::render_plan::{
    self, Child, Effect, ItemInput, ItemPlan, Technique, Texrender, Triggers,
};
use crate::scene_item_texture::Plan as TexturePlan;
use obs_graphics::matrix4::Matrix4;

/// The item, its sources, its texrender and the graphics calls of the draw.
pub trait ItemRender {
    /// `GS_DEBUG_MARKER_BEGIN_FORMAT(GS_DEBUG_COLOR_ITEM, "Item: %s",
    /// obs_source_get_name(item->source))`.
    fn marker_begin(&mut self);
    /// `GS_DEBUG_MARKER_END()`.
    fn marker_end(&mut self);
    /// `gs_get_color_space()`, an `enum gs_color_space`.
    fn current_space(&mut self) -> i32;
    /// `obs_source_get_color_space(item->source, 1, &current_space)`.
    fn source_space(&mut self, current_space: i32) -> i32;
    /// `gs_get_format_from_space(space)`, an `enum gs_color_format`.
    fn format_from_space(&mut self, space: i32) -> i32;
    /// `item->item_render != NULL`.
    fn has_texrender(&mut self) -> bool;
    /// `gs_texrender_get_format(item->item_render)`.
    fn texrender_format(&mut self) -> i32;
    /// `os_atomic_load_bool(&item->user_visible)`.
    fn user_visible(&mut self) -> bool;
    /// `scene_transition_active()` of the item's show ([`Child::Show`]) or
    /// hide ([`Child::Hide`]) transition.
    fn transition_active(&mut self, which: Child) -> bool;
    /// The item's crop, bounds crop, scale filter, blend method and type,
    /// and whether its source is a scene and the item a group.
    fn triggers(&mut self) -> Triggers;
    /// `item->output_scale`.
    fn output_scale(&mut self) -> (f32, f32);
    /// `obs && obs->video.graphics ? obs->video.sdr_white_level : 300.f`.
    fn sdr_white_level(&mut self) -> f32;
    /// `item->draw_transform`.
    fn draw_transform(&mut self) -> Matrix4;
    /// `gs_texrender_destroy(item->item_render)`, then the field cleared.
    fn texrender_destroy(&mut self);
    /// `item->item_render = gs_texrender_create(format, GS_ZS_NONE)`.
    fn texrender_create(&mut self, format: i32);
    /// `obs_source_get_width(item->source)`.
    fn width(&mut self) -> u32;
    /// `obs_source_get_height(item->source)`.
    fn height(&mut self) -> u32;
    /// The item's show or hide transition is not NULL.
    fn has_transition(&mut self, which: Child) -> bool;
    /// `gs_texrender_begin_with_color_space(item->item_render, cx, cy,
    /// space)`.
    fn texrender_begin(&mut self, cx: u32, cy: u32, space: i32) -> bool;
    /// `gs_clear(GS_CLEAR_COLOR, &(struct vec4){r, g, b, a}, 0.0f, 0)`.
    fn clear(&mut self, r: f32, g: f32, b: f32, a: f32);
    /// `gs_ortho(left, right, top, bottom, znear, zfar)`.
    fn ortho(&mut self, left: f32, right: f32, top: f32, bottom: f32, znear: f32, zfar: f32);
    /// `gs_matrix_scale3f(x, y, z)`.
    fn scale(&mut self, x: f32, y: f32, z: f32);
    /// `gs_matrix_translate3f(x, y, z)`.
    fn translate(&mut self, x: f32, y: f32, z: f32);
    /// `obs_transition_set_size()` of the item's show or hide transition.
    fn transition_set_size(&mut self, which: Child, cx: u32, cy: u32);
    /// `obs_source_video_render()` of the item's source, show or hide
    /// transition.
    fn video_render(&mut self, which: Child);
    /// `obs_source_set_texcoords_centered(item->source, centered)`.
    fn set_texcoords_centered(&mut self, centered: bool);
    /// `gs_texrender_end(item->item_render)`.
    fn texrender_end(&mut self);
    /// `gs_set_linear_srgb(linear_srgb)`, the previous state back.
    fn set_linear_srgb(&mut self, linear_srgb: bool) -> bool;
    /// `gs_matrix_push()`.
    fn matrix_push(&mut self);
    /// `gs_matrix_mul(&item->draw_transform)`.
    fn matrix_mul_draw_transform(&mut self);
    /// Whether this input requested a snapshot. Defaults to the original draw path.
    fn wants_backdrop(&self) -> bool {
        false
    }
    /// Offer the transformed placement to an opt-in overlay before compositing.
    fn draw_backdrop(&mut self, _crop_x: f32, _crop_y: f32) {}
    /// `gs_matrix_pop()`.
    fn matrix_pop(&mut self);
    /// `render_item_texture(item, &plan)`, with the plan's fields it reads.
    fn draw_texture(&mut self, plan: &TexturePlan);
}

/// `enum obs_scene_render_effect_id` of a plan's effect.
#[must_use]
pub const fn effect_id(effect: Effect) -> i32 {
    match effect {
        Effect::Default => 0,
        Effect::BilinearLowres => 1,
        Effect::Bicubic => 2,
        Effect::Lanczos => 3,
        Effect::Area => 4,
    }
}

/// `enum obs_scene_render_technique_id` of a plan's technique.
#[must_use]
pub const fn technique_id(technique: Technique) -> i32 {
    match technique {
        Technique::Draw => 0,
        Technique::DrawMultiply => 1,
        Technique::DrawTonemap => 2,
        Technique::DrawMultiplyTonemap => 3,
        Technique::DrawUpscale => 4,
        Technique::DrawUpscaleMultiply => 5,
        Technique::DrawUpscaleTonemap => 6,
        Technique::DrawUpscaleMultiplyTonemap => 7,
    }
}

/// The plan's fields `render_item_texture()` reads.
fn texture_plan(plan: &ItemPlan) -> TexturePlan {
    TexturePlan {
        effect: effect_id(plan.effect.effect),
        point_sampler: plan.effect.point_sampler,
        base_dimension: plan.effect.base_dimension,
        technique: technique_id(plan.technique),
        multiplier: plan.multiplier,
        blend_row: plan.blend_row,
    }
}

/// The show or hide transition sized to the source (its width, then its
/// height, read again) and rendered.
fn render_transition<T: ItemRender>(t: &mut T, which: Child) {
    let cx = t.width();
    let cy = t.height();
    t.transition_set_size(which, cx, cy);
    t.video_render(which);
}

/// `render_empty_item_transition(item, child)`: the running transition, if
/// the item has it, at size 0, so it still runs out (#573).
fn render_empty_item_transition<T: ItemRender>(t: &mut T, child: Child) {
    if child == Child::Source || !t.has_transition(child) {
        return;
    }
    t.transition_set_size(child, 0, 0);
    t.video_render(child);
}

/// `render_item(item)`.
pub fn item_render<T: ItemRender>(t: &mut T) {
    t.marker_begin();

    let current_space = t.current_space();
    let source_space = t.source_space(current_space);
    let format = t.format_from_space(source_space);

    let has_texrender = t.has_texrender();
    let format_matches = has_texrender && t.texrender_format() == format;
    let user_visible = t.user_visible();
    let show_active = user_visible && t.transition_active(Child::Show);
    let hide_active = !user_visible && t.transition_active(Child::Hide);

    let triggers = t.triggers();
    let (scale_x, scale_y) = t.output_scale();
    let input = ItemInput {
        triggers,
        scale_x,
        scale_y,
        sdr_white_level: t.sdr_white_level(),
        current_space,
        source_space,
        has_texrender,
        format_matches,
        user_visible,
        show_active,
        hide_active,
    };
    let draw_transform = t.draw_transform();
    let plan = render_plan::item_plan(&input, Some(&draw_transform));
    let child = plan.child;

    if matches!(
        plan.texrender_action,
        Texrender::Destroy | Texrender::Recreate
    ) {
        t.texrender_destroy();
    }
    if matches!(
        plan.texrender_action,
        Texrender::Create | Texrender::Recreate
    ) {
        t.texrender_create(format);
    }

    if t.has_texrender() {
        let width = t.width();
        let height = t.height();
        let size = render_plan::texrender_size(&triggers, width, height);

        if size.size_empty {
            render_empty_item_transition(t, child);
            t.marker_end();
            return;
        }

        let (cx, cy) = (size.cx, size.cy);
        if cx != 0 && cy != 0 && t.texrender_begin(cx, cy, source_space) {
            let cx_scale = width as f32 / cx as f32;
            let cy_scale = height as f32 / cy as f32;

            // White for Darken (#1406), see render_plan::clear_white().
            if plan.clear_white {
                t.clear(1.0, 1.0, 1.0, 1.0);
            } else {
                t.clear(0.0, 0.0, 0.0, 0.0);
            }
            t.ortho(0.0, width as f32, 0.0, height as f32, -100.0, 100.0);

            t.scale(cx_scale, cy_scale, 1.0);
            t.translate(-plan.crop_offset_x, -plan.crop_offset_y, 0.0);

            match child {
                Child::Show | Child::Hide => render_transition(t, child),
                Child::Source => {
                    t.set_texcoords_centered(true);
                    t.video_render(Child::Source);
                    t.set_texcoords_centered(false);
                }
            }

            t.texrender_end();
        }
    }

    composite_item(t, &input, &plan);
    t.marker_end();
}

/// Both direct and cached draws reach this point with the parent target active.
fn composite_item<T: ItemRender>(t: &mut T, input: &ItemInput, plan: &ItemPlan) {
    let triggers = input.triggers;
    let child = plan.child;
    let linear_srgb = if t.has_texrender() {
        plan.linear_srgb
    } else {
        true
    };
    let previous = t.set_linear_srgb(linear_srgb);
    t.matrix_push();
    t.matrix_mul_draw_transform();
    let textured = t.has_texrender();
    if t.wants_backdrop()
        && child == Child::Source
        && input.user_visible
        && !triggers.is_scene
        && !triggers.is_group
        && triggers.blend_type == render_plan::BLEND_NORMAL
        && triggers.blend_method == 0
        && input.current_space == render_plan::CS_SRGB
        && input.source_space == render_plan::CS_SRGB
        && textured == plan.use_texrender
    {
        t.draw_backdrop(plan.crop_offset_x, plan.crop_offset_y);
    }
    if textured {
        t.draw_texture(&texture_plan(plan));
    } else {
        match child {
            Child::Show | Child::Hide => render_transition(t, child),
            Child::Source => {
                let centered = if plan.use_texrender {
                    render_plan::texcoords_centered(&t.draw_transform())
                } else {
                    plan.texcoords_centered
                };
                t.set_texcoords_centered(centered);
                t.video_render(Child::Source);
                t.set_texcoords_centered(false);
            }
        }
    }
    t.matrix_pop();
    t.set_linear_srgb(previous);
}
