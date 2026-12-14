//! Safe core of `libobs/obs-scene-item-transform-update.c.h`: the scene item
//! transform update.
//!
//! The moved unit keeps the item's fields, the source size read, the
//! parent's video lock and the `item_transform` signal in C, and the canvas
//! conversions of the item's scale, position and bounds behind
//! `obs-scene.c.h`'s seams. These functions are the decisions:
//! - [`compose`] (`compute_item_transform` and `calculate_bounds_data`): the
//!   crop the item keeps, the size left after it, the draw and box matrices
//!   from the item's scale, position, bounds, alignment and rotation;
//! - [`update`] (`update_item_transform`): the defer check, the source size
//!   read, the composition under the parent's video lock, the signal after
//!   unlocking and, with `update_tex`, the cleared `update_transform` flag;
//! - [`needs_update`] (`item_needs_transform_update`): the flag, a source
//!   size that is not the one of the last transform, or a new scene size;
//! - [`scene_size_changed`]: the scene's size against the one its last
//!   render saw, stored only on a change;
//! - [`cropped_width`] and [`cropped_height`] (`calc_cx`, `calc_cy`): the
//!   size left after the item's crop and bounds crop.
//!
//! The C reads the item's fields once per composition and writes the results
//! back as it goes; [`Host::state`] hands them over, [`Host::apply`] takes
//! the results, and every other [`Host`] method is one call of the unit.
//! Nothing here keeps state, takes a lock or calls libobs itself.
//!
//! The C's two `int32_t` truncations of a scaled size (`cx` times
//! `scale.x`) are characterized, not endorsed: in C's defined domain they
//! truncate toward 0 through `int32_t`, which is what the private
//! `scaled_size` does, and outside it (a product past `int32`'s range, or
//! NaN) C is undefined and Rust saturates, as in [`crate::bounds_place`].
//!
//! The C writes the item as it composes: `prepare()` writes the crop, the
//! bounds crop and the last size before the canvas reads, and the rest follow
//! each step. The Rust reads those fields once, through [`Host::state`], and
//! writes every result once, through [`Host::apply`], still under the lock.
//! Nothing the composition reads in between is one of them (the canvas seams
//! read the parent scene, the source size its source), so the order is not
//! observable, and the Tier 3 parity test compares the final item byte for
//! byte.
//!
//! No intentional differences.

#![deny(
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unreachable
)]

use obs_graphics::matrix4::Matrix4;
use obs_graphics::vec2::Vec2;

use crate::bounds::BoundsType;
use crate::bounds_place::{self, Crop, Placement};
use crate::crop::cropped_size;
use crate::item_transform;
use crate::transform_update::{self, Size};

/// The item fields the composition reads and writes.
///
/// The C reads them under the parent's video lock, in the order
/// `compute_item_transform()` used; the item's `parent`, `source`, `id`,
/// reference counts and render state are not among them.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct State {
    /// `item->crop`: the item's own crop, rescaled for a nested scene.
    pub crop: Crop,
    /// `item->bounds_crop`: zeroed by the composition and set by the bounds
    /// placement.
    pub bounds_crop: Crop,
    /// `item->last_width` and `last_height`: the size the transform was last
    /// composed at.
    pub last_size: Size,
    /// `item->absolute_coordinates`: the scale, position and bounds are
    /// already canvas coordinates.
    pub absolute_coordinates: bool,
    /// `item->is_scene`: the item's source is a scene (a nested one when the
    /// item is not a group).
    pub is_scene: bool,
    /// `item->pos`: the item's position, relative to the canvas unless
    /// `absolute_coordinates`.
    pub pos: Vec2,
    /// `item->scale`: the item's scale, relative to the canvas unless
    /// `absolute_coordinates`.
    pub scale: Vec2,
    /// `item->bounds`: the bounds in canvas coordinates when
    /// `absolute_coordinates` and relative to the canvas otherwise.
    pub bounds: Vec2,
    /// `item->bounds_type` as the C's `int`.
    pub bounds_type: i32,
    /// `item->bounds_align`: the `OBS_ALIGN_*` bits of the placement.
    pub bounds_align: u32,
    /// `item->crop_to_bounds`: the bounds placement also crops the item.
    pub crop_to_bounds: bool,
    /// `item->align`: the `OBS_ALIGN_*` bits of the draw and box origins.
    pub align: u32,
    /// `item->rot`: the rotation in degrees.
    pub rot: f32,
}

/// The item fields the composition writes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Computed {
    /// `item->crop`: the nested scene's rescale applied.
    pub crop: Crop,
    /// `item->bounds_crop`: zeroed, or the bounds placement's crop.
    pub bounds_crop: Crop,
    /// `item->last_width` and `last_height`: the source size.
    pub last_size: Size,
    /// `item->draw_transform`: scale, draw origin, rotation and position.
    pub draw_transform: Matrix4,
    /// `item->box_transform`: the bounds scale or the source's box scale
    /// around the box origin, with the same rotation and position.
    pub box_transform: Matrix4,
    /// `item->output_scale`: the draw scale.
    pub output_scale: Vec2,
    /// `item->box_scale`: the box scale.
    pub box_scale: Vec2,
}

/// The `DEBUG_TRANSFORM` output of `compute_item_transform()`, in the C's
/// order. No build defines that macro; the C unit and
/// `obs-scene-item-transform-update-fields.c.h` keep the same two dumps.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Log {
    /// `Transform updated for "<source name>":`
    Source,
    /// The draw matrix.
    DrawTransform,
    /// The box matrix.
    BoxTransform,
}

/// The item and the calls that leave the core.
pub trait Host {
    /// `item->crop` and the rest of [`State`], read together under the
    /// parent's video lock.
    fn state(&mut self) -> State;
    /// Writes [`Computed`] back to the item fields, under the same lock.
    fn apply(&mut self, computed: Computed);
    /// `item_canvas_scale()`: the item's scale in canvas coordinates.
    fn canvas_scale(&mut self) -> Vec2;
    /// `pos_to_absolute(&position, &item->pos, item)`.
    fn pos_to_absolute(&mut self) -> Vec2;
    /// `size_to_absolute(&bounds, &item->bounds, item)`.
    fn bounds_to_absolute(&mut self) -> Vec2;
    /// `obs_source_get_width()` and `obs_source_get_height()` of the item's
    /// source.
    fn source_size(&mut self) -> Size;
    /// `os_atomic_load_long(&item->defer_update)`.
    fn defer_update(&mut self) -> i64;
    /// `os_atomic_load_bool(&item->update_transform)`.
    fn update_transform(&mut self) -> bool;
    /// `os_atomic_set_bool(&item->update_transform, false)`.
    fn clear_update_transform(&mut self);
    /// `video_lock(item->parent)`, for an item that has a parent.
    fn lock(&mut self);
    /// `video_unlock(item->parent)`.
    fn unlock(&mut self);
    /// `signal_parent(item->parent, "item_transform", ...)` with the item.
    fn signal(&mut self);
    /// One `DEBUG_TRANSFORM` dump.
    fn log(&mut self, log: Log);
}

/// The scene `scene_size_changed()` reads: its size and the one its last
/// render saw.
pub trait Scene {
    /// `scene_getwidth()` and `scene_getheight()`.
    fn size(&mut self) -> Size;
    /// `scene->last_width` and `scene->last_height`.
    fn last_size(&mut self) -> Size;
    /// Stores the render's size in `scene->last_width` and `last_height`.
    fn set_last_size(&mut self, size: Size);
}

/// `compute_item_transform()` and `calculate_bounds_data()`: the composition
/// of the item's transform from `state`, `size` (the source's) and
/// `update_tex` (whether the update also redraws it), then [`Host::apply`].
///
/// The caller holds the parent's video lock, as the C did.
pub fn compose<H: Host>(state: &State, host: &mut H, size: Size, update_tex: bool) -> Computed {
    // Reset bounds crop, adjust crop on nested scenes (if any).
    let prepared = item_transform::prepare(
        state.crop,
        state.last_size.width,
        state.last_size.height,
        size.width,
        size.height,
        update_tex && state.is_scene,
    );
    let mut cx = prepared.cx;
    let mut cy = prepared.cy;
    let width = cx;
    let height = cy;

    let mut origin = Vec2::new(0.0, 0.0);
    let mut scale;
    let position;
    if state.absolute_coordinates {
        scale = state.scale;
        position = state.pos;
    } else {
        scale = host.canvas_scale();
        position = host.pos_to_absolute();
    }

    /* ----------------------- */

    let mut bounds_crop = prepared.bounds_crop;
    if item_transform::bounded(state.bounds_type) {
        // calculate_bounds_data(): fit the item into its bounds.
        let bounds = if state.absolute_coordinates {
            state.bounds
        } else {
            host.bounds_to_absolute()
        };
        let placed = bounds_place::bounds_place(
            BoundsType::from_c(state.bounds_type),
            bounds,
            Placement {
                origin,
                scale,
                cx,
                cy,
                crop: bounds_crop,
            },
            state.bounds_align,
            state.crop_to_bounds,
        );
        origin = placed.origin;
        scale = placed.scale;
        cx = placed.cx;
        cy = placed.cy;
        bounds_crop = placed.crop;
    } else {
        // The scaled size is truncated through int32_t, so a flipped item's
        // negative product keeps its place (#2637).
        cx = scaled_size(cx, scale.x);
        cy = scaled_size(cy, scale.y);
    }

    origin = bounds_place::add_alignment(origin, state.align, cx as i32, cy as i32);

    let draw_transform = item_transform::matrix(scale, origin, state.rot, position);

    host.log(Log::Source);
    host.log(Log::DrawTransform);

    let output_scale = scale;

    /* ----------------------- */

    if item_transform::bounded(state.bounds_type) {
        scale = if state.absolute_coordinates {
            state.bounds
        } else {
            host.bounds_to_absolute()
        };
    } else {
        scale = item_transform::box_scale(scale, width, height);
    }

    let box_scale = scale;

    let base_origin = bounds_place::add_alignment(
        Vec2::new(0.0, 0.0),
        state.align,
        scale.x as i32,
        scale.y as i32,
    );

    let box_transform = item_transform::matrix(scale, base_origin, state.rot, position);

    host.log(Log::BoxTransform);

    let computed = Computed {
        crop: prepared.crop,
        bounds_crop,
        last_size: Size::new(prepared.last_width, prepared.last_height),
        draw_transform,
        box_transform,
        output_scale,
        box_scale,
    };
    host.apply(computed);
    computed
}

/// `update_item_transform()`: nothing while the item defers its updates,
/// otherwise the source size, the composition under the parent's video lock,
/// the signal after unlocking, and the cleared flag when `update_tex`.
pub fn update<H: Host>(host: &mut H, update_tex: bool) {
    if host.defer_update() > 0 {
        return;
    }

    // Read before locking, as get_width can reach plugin code.
    let size = host.source_size();

    host.lock();
    let state = host.state();
    compose(&state, host, size, update_tex);
    host.unlock();

    host.signal();

    if update_tex {
        host.clear_update_transform();
    }
}

/// `item_needs_transform_update()`: `update_transform` is set, the source
/// size is not the one of the last transform, or the scene's size changed.
/// The source size is read only when the flag is clear.
#[must_use]
pub fn needs_update<H: Host>(host: &mut H, scene_size_changed: bool) -> bool {
    let update_transform = host.update_transform();
    // The C's `||` stopped at the flag and passed 0 x 0 otherwise.
    let source = if update_transform {
        Size::new(0, 0)
    } else {
        host.source_size()
    };
    let last = host.state().last_size;
    transform_update::item_needs_update(update_transform, last, source, scene_size_changed)
}

/// `scene_size_changed()`: whether the scene has a size the render has not
/// seen, storing it when it does.
#[must_use]
pub fn scene_size_changed<S: Scene>(scene: &mut S) -> bool {
    let now = scene.size();
    let mut last = scene.last_size();
    let changed = transform_update::scene_size(&mut last, now);
    if changed {
        scene.set_last_size(last);
    }
    changed
}

/// `calc_cx()`: the width left after the item's crop and bounds crop.
#[must_use]
pub fn cropped_width(state: &State, width: u32) -> u32 {
    cropped_size(
        width,
        state.crop.left,
        state.crop.right,
        state.bounds_crop.left,
        state.bounds_crop.right,
    )
}

/// `calc_cy()`: the height left after the item's crop and bounds crop.
#[must_use]
pub fn cropped_height(state: &State, height: u32) -> u32 {
    cropped_size(
        height,
        state.crop.top,
        state.crop.bottom,
        state.bounds_crop.top,
        state.bounds_crop.bottom,
    )
}

/// `(uint32_t)(int32_t)((float)size * scale)`: one float multiply, then the
/// C's two casts, truncating toward 0 through `int32_t`.
///
/// Past `int32`'s range (or for NaN) C is undefined and Rust's `as`
/// saturates, the convention [`crate::bounds_place`] documents.
fn scaled_size(size: u32, scale: f32) -> u32 {
    // C's (float)size: the nearest float, ties to even.
    let product = size as f32 * scale;
    (product as i32) as u32
}
