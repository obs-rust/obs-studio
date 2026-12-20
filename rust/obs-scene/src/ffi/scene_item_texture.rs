//! `render_item_texture()` over the private adapter
//! `libobs/obs-scenes-item-texture-fields.c.h`, which keeps the item's
//! texrender, `obs->video`'s effects and point sampler, the blend table read
//! and every `gs_*` call in C. No layout is mirrored: the item, textures,
//! effects and parameters stay opaque, and the plan's fields cross as
//! values.
use crate::scene_item_texture::{self, BlendRow, EffectSlot, ItemTexture, Plan};
use core::ffi::{CStr, c_char, c_void};

unsafe extern "C" {
    fn obs_scene_item_texture_get(item: *mut c_void) -> *mut c_void;
    fn obs_scene_item_texture_marker_begin();
    fn obs_scene_item_texture_marker_end();
    fn obs_scene_item_texture_width(tex: *mut c_void) -> u32;
    fn obs_scene_item_texture_height(tex: *mut c_void) -> u32;
    fn obs_scene_item_texture_effect(slot: i32) -> *mut c_void;
    fn obs_scene_item_texture_param(effect: *mut c_void, name: *const c_char) -> *mut c_void;
    fn obs_scene_item_texture_point_sampler(image: *mut c_void);
    fn obs_scene_item_texture_set_vec2(param: *mut c_void, x: f32, y: f32);
    fn obs_scene_item_texture_set_float(param: *mut c_void, value: f32);
    fn obs_scene_item_texture_blend_push();
    fn obs_scene_item_texture_blend_row(
        row: i32,
        src_color: *mut i32,
        dst_color: *mut i32,
        src_alpha: *mut i32,
        dst_alpha: *mut i32,
        op: *mut i32,
    );
    fn obs_scene_item_texture_blend_function(
        src_color: i32,
        dst_color: i32,
        src_alpha: i32,
        dst_alpha: i32,
    );
    fn obs_scene_item_texture_blend_op(op: i32);
    fn obs_scene_item_texture_loop(effect: *mut c_void, technique: *const c_char) -> bool;
    fn obs_scene_item_texture_draw(tex: *mut c_void);
    fn obs_scene_item_texture_blend_pop();
}

/// A texture, effect or parameter pointer as the adapter returned it.
#[derive(Clone, Copy)]
struct Ptr(*mut c_void);

fn non_null(ptr: *mut c_void) -> Option<Ptr> {
    (!ptr.is_null()).then_some(Ptr(ptr))
}

/// `enum obs_scene_render_effect_id` of `obs-scene-render-plan.h`.
const fn slot_id(slot: EffectSlot) -> i32 {
    match slot {
        EffectSlot::Default => 0,
        EffectSlot::BilinearLowres => 1,
        EffectSlot::Bicubic => 2,
        EffectSlot::Lanczos => 3,
        EffectSlot::Area => 4,
    }
}

/// The adapter, for the item the caller passed.
struct Live {
    item: *mut c_void,
}

// SAFETY (every call below): the item is the live one `render_item()`
// passed, on the graphics thread under its scene's video lock (the gs_*
// calls need the graphics context); every texture, effect and parameter is
// one the adapter just returned, passed on unchanged in the original's
// order; the names are NUL-terminated statics.
impl ItemTexture for Live {
    type Texture = Ptr;
    type Effect = Ptr;
    type Param = Ptr;

    fn texture(&mut self) -> Option<Ptr> {
        // SAFETY: see the impl.
        non_null(unsafe { obs_scene_item_texture_get(self.item) })
    }

    fn marker_begin(&mut self) {
        // SAFETY: see the impl.
        unsafe { obs_scene_item_texture_marker_begin() }
    }

    fn marker_end(&mut self) {
        // SAFETY: see the impl; the core opened the marker.
        unsafe { obs_scene_item_texture_marker_end() }
    }

    fn width(&mut self, tex: Ptr) -> u32 {
        // SAFETY: see the impl.
        unsafe { obs_scene_item_texture_width(tex.0) }
    }

    fn height(&mut self, tex: Ptr) -> u32 {
        // SAFETY: see the impl.
        unsafe { obs_scene_item_texture_height(tex.0) }
    }

    fn effect(&mut self, slot: EffectSlot) -> Ptr {
        // SAFETY: see the impl; the slot is in the enum.
        Ptr(unsafe { obs_scene_item_texture_effect(slot_id(slot)) })
    }

    fn param(&mut self, effect: Ptr, name: &'static CStr) -> Option<Ptr> {
        // SAFETY: see the impl.
        non_null(unsafe { obs_scene_item_texture_param(effect.0, name.as_ptr()) })
    }

    fn set_point_sampler(&mut self, image: Option<Ptr>) {
        let image = image.map_or(core::ptr::null_mut(), |p| p.0);
        // SAFETY: see the impl; NULL as the original passes it.
        unsafe { obs_scene_item_texture_point_sampler(image) }
    }

    fn set_vec2(&mut self, param: Ptr, x: f32, y: f32) {
        // SAFETY: see the impl.
        unsafe { obs_scene_item_texture_set_vec2(param.0, x, y) }
    }

    fn set_float(&mut self, param: Ptr, value: f32) {
        // SAFETY: see the impl.
        unsafe { obs_scene_item_texture_set_float(param.0, value) }
    }

    fn blend_push(&mut self) {
        // SAFETY: see the impl.
        unsafe { obs_scene_item_texture_blend_push() }
    }

    fn blend_row(&mut self, row: i32) -> BlendRow {
        let mut r = BlendRow {
            src_color: 0,
            dst_color: 0,
            src_alpha: 0,
            dst_alpha: 0,
            op: 0,
        };
        // SAFETY: see the impl; the row is the plan's, in the table
        // (obs_scene_render_blend_row()), and the outputs are locals.
        unsafe {
            obs_scene_item_texture_blend_row(
                row,
                &raw mut r.src_color,
                &raw mut r.dst_color,
                &raw mut r.src_alpha,
                &raw mut r.dst_alpha,
                &raw mut r.op,
            );
        }
        r
    }

    fn blend_function_separate(
        &mut self,
        src_color: i32,
        dst_color: i32,
        src_alpha: i32,
        dst_alpha: i32,
    ) {
        // SAFETY: see the impl; the values are the table row's.
        unsafe { obs_scene_item_texture_blend_function(src_color, dst_color, src_alpha, dst_alpha) }
    }

    fn blend_op(&mut self, op: i32) {
        // SAFETY: see the impl; the value is the table row's.
        unsafe { obs_scene_item_texture_blend_op(op) }
    }

    fn effect_loop(&mut self, effect: Ptr, technique: &'static CStr) -> bool {
        // SAFETY: see the impl.
        unsafe { obs_scene_item_texture_loop(effect.0, technique.as_ptr()) }
    }

    fn draw(&mut self, tex: Ptr) {
        // SAFETY: see the impl; inside a pass of the effect.
        unsafe { obs_scene_item_texture_draw(tex.0) }
    }

    fn blend_pop(&mut self) {
        // SAFETY: see the impl; the core pushed first.
        unsafe { obs_scene_item_texture_blend_pop() }
    }
}

/// `render_item_texture(item, plan)`: hidden (`rust-hidden.d`); the static
/// `render_item_texture()` of `obs-scenes-item-texture-fields.c.h`, which
/// `render_item()` calls, passes the plan's fields the draw reads.
///
/// # Safety
/// As the original: `item` is a live scene item on the graphics thread,
/// under its scene's video lock; `blend_row` is a row of
/// `obs_blend_mode_params`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_scene_item_texture_run(
    item: *mut c_void,
    effect: i32,
    point_sampler: bool,
    base_dimension: bool,
    technique: i32,
    multiplier: f32,
    blend_row: i32,
) {
    let plan = Plan {
        effect,
        point_sampler,
        base_dimension,
        technique,
        multiplier,
        blend_row,
    };
    scene_item_texture::item_texture(&mut Live { item }, &plan);
}
