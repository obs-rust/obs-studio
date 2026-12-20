//! `render_item()` over the private adapter
//! `libobs/obs-scenes-item-render-fields.c.h`, which keeps the item's
//! layout, its sources and texrender, `obs->video`'s SDR white level, the
//! debug marker, `scene_transition_active()` and every `gs_*` and
//! `obs_source_*` call in C. No layout is mirrored: the item stays opaque,
//! the trigger fields cross in the render plan's own
//! `struct obs_scene_render_triggers` and the draw transform as the public
//! `struct matrix4`.
use crate::ffi::scene_render_plan::obs_scene_render_triggers;
use crate::render_plan::{Child, Triggers};
use crate::scene_item_render::{self, ItemRender};
use crate::scene_item_texture::Plan as TexturePlan;
use core::ffi::c_void;
use obs_graphics::ffi::matrix4::matrix4;
use obs_graphics::matrix4::Matrix4;

unsafe extern "C" {
    fn obs_scene_item_render_marker_begin(item: *mut c_void);
    fn obs_scene_item_render_marker_end();
    fn obs_scene_item_render_current_space() -> i32;
    fn obs_scene_item_render_source_space(item: *mut c_void, current_space: i32) -> i32;
    fn obs_scene_item_render_format(space: i32) -> i32;
    fn obs_scene_item_render_has_texrender(item: *const c_void) -> bool;
    fn obs_scene_item_render_texrender_format(item: *mut c_void) -> i32;
    fn obs_scene_item_render_user_visible(item: *mut c_void) -> bool;
    fn obs_scene_item_render_transition_active(item: *mut c_void, which: i32) -> bool;
    fn obs_scene_item_render_triggers(
        item: *const c_void,
        triggers: *mut obs_scene_render_triggers,
    ) -> bool;
    fn obs_scene_item_render_output_scale(item: *const c_void, x: *mut f32, y: *mut f32);
    fn obs_scene_item_render_sdr_white_level() -> f32;
    fn obs_scene_item_render_draw_transform(item: *const c_void, m: *mut matrix4);
    fn obs_scene_item_render_texrender_destroy(item: *mut c_void);
    fn obs_scene_item_render_texrender_create(item: *mut c_void, format: i32);
    fn obs_scene_item_render_width(item: *mut c_void) -> u32;
    fn obs_scene_item_render_height(item: *mut c_void) -> u32;
    fn obs_scene_item_render_has_transition(item: *const c_void, which: i32) -> bool;
    fn obs_scene_item_render_texrender_begin(
        item: *mut c_void,
        cx: u32,
        cy: u32,
        space: i32,
    ) -> bool;
    fn obs_scene_item_render_clear(r: f32, g: f32, b: f32, a: f32);
    fn obs_scene_item_render_ortho(
        left: f32,
        right: f32,
        top: f32,
        bottom: f32,
        znear: f32,
        zfar: f32,
    );
    fn obs_scene_item_render_scale(x: f32, y: f32, z: f32);
    fn obs_scene_item_render_translate(x: f32, y: f32, z: f32);
    fn obs_scene_item_render_transition_set_size(item: *mut c_void, which: i32, cx: u32, cy: u32);
    fn obs_scene_item_render_video_render(item: *mut c_void, which: i32);
    fn obs_scene_item_render_texcoords_centered(item: *mut c_void, centered: bool);
    fn obs_scene_item_render_texrender_end(item: *mut c_void);
    fn obs_scene_item_render_linear_srgb(linear_srgb: bool) -> bool;
    fn obs_scene_item_render_matrix_push();
    fn obs_scene_item_render_matrix_mul(item: *mut c_void);
    fn obs_scene_item_render_backdrop(item: *mut c_void, x: f32, y: f32);
    fn obs_scene_item_render_matrix_pop();
    fn obs_scene_item_render_texture(
        item: *mut c_void,
        effect: i32,
        point_sampler: bool,
        base_dimension: bool,
        technique: i32,
        multiplier: f32,
        blend_row: i32,
    );
}

/// `enum obs_scene_render_child_id` of `obs-scene-render-plan.h`.
const fn child_id(which: Child) -> i32 {
    match which {
        Child::Source => 0,
        Child::Show => 1,
        Child::Hide => 2,
    }
}

/// The adapter, for the item the caller passed.
struct Live {
    backdrop: bool,
    item: *mut c_void,
}

// SAFETY (every call below): the item is the live one `render_item()`'s
// caller passed, on the graphics thread under its scene's video lock (the
// gs_* calls need the graphics context, the field reads the lock); `which`
// is a value of the enum, a transition named only where the original names
// it (the adapter passes NULL on to obs_transition_set_size() and
// obs_source_video_render() as the original would); the out-pointers are
// locals.
impl ItemRender for Live {
    fn marker_begin(&mut self) {
        // SAFETY: see the impl.
        unsafe { obs_scene_item_render_marker_begin(self.item) }
    }

    fn marker_end(&mut self) {
        // SAFETY: see the impl; the core opened the marker.
        unsafe { obs_scene_item_render_marker_end() }
    }

    fn current_space(&mut self) -> i32 {
        // SAFETY: see the impl.
        unsafe { obs_scene_item_render_current_space() }
    }

    fn source_space(&mut self, current_space: i32) -> i32 {
        // SAFETY: see the impl; the space is the one gs_get_color_space()
        // gave.
        unsafe { obs_scene_item_render_source_space(self.item, current_space) }
    }

    fn format_from_space(&mut self, space: i32) -> i32 {
        // SAFETY: see the impl.
        unsafe { obs_scene_item_render_format(space) }
    }

    fn has_texrender(&mut self) -> bool {
        // SAFETY: see the impl.
        unsafe { obs_scene_item_render_has_texrender(self.item) }
    }

    fn texrender_format(&mut self) -> i32 {
        // SAFETY: see the impl; the core asks only with a texrender there.
        unsafe { obs_scene_item_render_texrender_format(self.item) }
    }

    fn user_visible(&mut self) -> bool {
        // SAFETY: see the impl.
        unsafe { obs_scene_item_render_user_visible(self.item) }
    }

    fn transition_active(&mut self, which: Child) -> bool {
        // SAFETY: see the impl; scene_transition_active() takes NULL.
        unsafe { obs_scene_item_render_transition_active(self.item, child_id(which)) }
    }

    fn triggers(&mut self) -> Triggers {
        let mut t = obs_scene_render_triggers::default();
        // SAFETY: see the impl.
        self.backdrop = unsafe { obs_scene_item_render_triggers(self.item, &raw mut t) };
        Triggers::from(t)
    }

    fn output_scale(&mut self) -> (f32, f32) {
        let (mut x, mut y) = (0.0, 0.0);
        // SAFETY: see the impl.
        unsafe { obs_scene_item_render_output_scale(self.item, &raw mut x, &raw mut y) };
        (x, y)
    }

    fn sdr_white_level(&mut self) -> f32 {
        // SAFETY: see the impl.
        unsafe { obs_scene_item_render_sdr_white_level() }
    }

    fn draw_transform(&mut self) -> Matrix4 {
        let mut m = matrix4::default();
        // SAFETY: see the impl.
        unsafe { obs_scene_item_render_draw_transform(self.item, &raw mut m) };
        Matrix4::from(m)
    }

    fn texrender_destroy(&mut self) {
        // SAFETY: see the impl; gs_texrender_destroy() takes NULL.
        unsafe { obs_scene_item_render_texrender_destroy(self.item) }
    }

    fn texrender_create(&mut self, format: i32) {
        // SAFETY: see the impl; the format is gs_get_format_from_space()'s.
        unsafe { obs_scene_item_render_texrender_create(self.item, format) }
    }

    fn width(&mut self) -> u32 {
        // SAFETY: see the impl.
        unsafe { obs_scene_item_render_width(self.item) }
    }

    fn height(&mut self) -> u32 {
        // SAFETY: see the impl.
        unsafe { obs_scene_item_render_height(self.item) }
    }

    fn has_transition(&mut self, which: Child) -> bool {
        // SAFETY: see the impl.
        unsafe { obs_scene_item_render_has_transition(self.item, child_id(which)) }
    }

    fn texrender_begin(&mut self, cx: u32, cy: u32, space: i32) -> bool {
        // SAFETY: see the impl; the core begins only with a texrender there.
        unsafe { obs_scene_item_render_texrender_begin(self.item, cx, cy, space) }
    }

    fn clear(&mut self, r: f32, g: f32, b: f32, a: f32) {
        // SAFETY: see the impl; inside the begun texrender.
        unsafe { obs_scene_item_render_clear(r, g, b, a) }
    }

    fn ortho(&mut self, left: f32, right: f32, top: f32, bottom: f32, znear: f32, zfar: f32) {
        // SAFETY: see the impl.
        unsafe { obs_scene_item_render_ortho(left, right, top, bottom, znear, zfar) }
    }

    fn scale(&mut self, x: f32, y: f32, z: f32) {
        // SAFETY: see the impl.
        unsafe { obs_scene_item_render_scale(x, y, z) }
    }

    fn translate(&mut self, x: f32, y: f32, z: f32) {
        // SAFETY: see the impl.
        unsafe { obs_scene_item_render_translate(x, y, z) }
    }

    fn transition_set_size(&mut self, which: Child, cx: u32, cy: u32) {
        // SAFETY: see the impl.
        unsafe { obs_scene_item_render_transition_set_size(self.item, child_id(which), cx, cy) }
    }

    fn video_render(&mut self, which: Child) {
        // SAFETY: see the impl.
        unsafe { obs_scene_item_render_video_render(self.item, child_id(which)) }
    }

    fn set_texcoords_centered(&mut self, centered: bool) {
        // SAFETY: see the impl.
        unsafe { obs_scene_item_render_texcoords_centered(self.item, centered) }
    }

    fn texrender_end(&mut self) {
        // SAFETY: see the impl; the core began it.
        unsafe { obs_scene_item_render_texrender_end(self.item) }
    }

    fn set_linear_srgb(&mut self, linear_srgb: bool) -> bool {
        // SAFETY: see the impl.
        unsafe { obs_scene_item_render_linear_srgb(linear_srgb) }
    }

    fn matrix_push(&mut self) {
        // SAFETY: see the impl.
        unsafe { obs_scene_item_render_matrix_push() }
    }

    fn matrix_mul_draw_transform(&mut self) {
        // SAFETY: see the impl; the core pushed first.
        unsafe { obs_scene_item_render_matrix_mul(self.item) }
    }

    fn wants_backdrop(&self) -> bool {
        self.backdrop
    }

    fn draw_backdrop(&mut self, x: f32, y: f32) {
        // SAFETY: the scene lock and graphics context cover this placement.
        unsafe { obs_scene_item_render_backdrop(self.item, x, y) }
    }

    fn matrix_pop(&mut self) {
        // SAFETY: see the impl; the core pushed first.
        unsafe { obs_scene_item_render_matrix_pop() }
    }

    fn draw_texture(&mut self, plan: &TexturePlan) {
        // SAFETY: see the impl; the core draws only with a texrender there,
        // and the blend row is the plan's, in the table.
        unsafe {
            obs_scene_item_render_texture(
                self.item,
                plan.effect,
                plan.point_sampler,
                plan.base_dimension,
                plan.technique,
                plan.multiplier,
                plan.blend_row,
            );
        }
    }
}

/// `render_item(item)`: hidden (`rust-hidden.d`); the static `render_item()`
/// of `obs-scenes-item-render-fields.c.h`, which `scene_video_render()`'s
/// adapter calls for every item it draws.
///
/// # Safety
/// As the original: `item` is a live scene item on the graphics thread,
/// under its scene's video lock.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_scene_item_render_run(item: *mut c_void) {
    scene_item_render::item_render(&mut Live {
        item,
        backdrop: false,
    });
}
