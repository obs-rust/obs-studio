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
//! call behind [`ItemRender`]. No intentional differences.

use crate::render_plan::{Child, Triggers};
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
    /// `gs_matrix_pop()`.
    fn matrix_pop(&mut self);
    /// `render_item_texture(item, &plan)`, with the plan's fields it reads.
    fn draw_texture(&mut self, plan: &TexturePlan);
}

/// `enum obs_scene_render_effect_id` of a plan's effect.
#[must_use]
pub fn effect_id(effect: crate::render_plan::Effect) -> i32 {
    let _ = effect;
    todo!("render_item (#7313)")
}

/// `enum obs_scene_render_technique_id` of a plan's technique.
#[must_use]
pub fn technique_id(technique: crate::render_plan::Technique) -> i32 {
    let _ = technique;
    todo!("render_item (#7313)")
}

/// `render_item(item)`.
pub fn item_render<T: ItemRender>(t: &mut T) {
    let _ = t;
    todo!("render_item (#7313)")
}
