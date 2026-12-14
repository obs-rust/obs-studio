//! C ABI for `libobs/obs-scene-item-transform-update.c.h`.
//!
//! The five functions `obs-scene.c.h` calls (`calc_cx`, `calc_cy`,
//! `update_item_transform`, `item_needs_transform_update` and
//! `scene_size_changed`) stay hidden (`rust-hidden.d`). The unit keeps the
//! item's fields, its atomics, the source size reads, the parent's video
//! lock, the `item_transform` signal and the `DEBUG_TRANSFORM` dumps in C;
//! `obs-scene-item-transform-update-fields.c.h` lends the fields as one view
//! of pointers and performs those calls, so no item or scene struct is
//! mirrored here. The canvas conversions are `obs-scene.c.h`'s seams
//! (`obs_sceneitem_*_canvas_read()`), which this file only calls.
//!
//! Every shim converts and calls the safe core in
//! [`crate::item_transform_update`]; none takes a lock of its own.
//!
//! No intentional differences.

use core::ffi::{c_int, c_long, c_void};
use core::mem::MaybeUninit;
use core::ptr;

use obs_graphics::ffi::matrix4::matrix4;
use obs_graphics::ffi::vec2::vec2;
use obs_graphics::vec2::Vec2;

use crate::ffi::item_bounds_getters::SceneItemPrefix;
use crate::ffi::scene_bounds_place::SceneItemCrop;
use crate::item_transform_update::{self as port, Computed, Host, Log, Scene, State};
use crate::transform_update::Size;

/// `struct obs_scene_item_transform_update_fields`, filled by
/// `obs_scene_item_transform_update_fields()` of
/// `obs-scene-item-transform-update-fields.c.h`: the item fields the
/// composition reads and writes, each one a pointer into the item.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
#[allow(non_camel_case_types)]
pub struct obs_scene_item_transform_update_fields {
    pub crop: *mut SceneItemCrop,
    pub bounds_crop: *mut SceneItemCrop,
    pub pos: *mut vec2,
    pub scale: *mut vec2,
    pub bounds: *mut vec2,
    pub output_scale: *mut vec2,
    pub box_scale: *mut vec2,
    pub draw_transform: *mut matrix4,
    pub box_transform: *mut matrix4,
    pub last_width: *mut u32,
    pub last_height: *mut u32,
    pub align: *mut u32,
    pub bounds_align: *mut u32,
    pub bounds_type: *mut c_int,
    pub absolute_coordinates: *mut bool,
    pub crop_to_bounds: *mut bool,
    pub is_scene: *mut bool,
    pub rot: *mut f32,
}

unsafe extern "C" {
    fn obs_scene_item_transform_update_fields(
        item: *mut c_void,
        fields: *mut obs_scene_item_transform_update_fields,
    );
    fn obs_scene_item_transform_update_defer_update(item: *const c_void) -> c_long;
    fn obs_scene_item_transform_update_update_transform(item: *const c_void) -> bool;
    fn obs_scene_item_transform_update_clear_update_transform(item: *mut c_void);
    fn obs_scene_item_transform_update_source_width(item: *const c_void) -> u32;
    fn obs_scene_item_transform_update_source_height(item: *const c_void) -> u32;
    fn obs_scene_item_transform_update_lock(item: *mut c_void) -> *mut c_void;
    fn obs_scene_item_transform_update_unlock(scene: *mut c_void);
    fn obs_scene_item_transform_update_signal(item: *mut c_void);
    fn obs_scene_item_transform_update_log(item: *mut c_void, step: c_int);
    fn obs_scene_item_transform_update_scene_width(scene: *mut c_void) -> u32;
    fn obs_scene_item_transform_update_scene_height(scene: *mut c_void) -> u32;
    fn obs_scene_item_transform_update_scene_last_size(
        scene: *const c_void,
        width: *mut u32,
        height: *mut u32,
    );
    fn obs_scene_item_transform_update_scene_store_last_size(
        scene: *mut c_void,
        width: u32,
        height: u32,
    );

    /// `obs-scene.c.h`'s private seams, which keep the canvas dimensions.
    fn obs_sceneitem_scale_canvas_read(dst: *mut vec2, item: *const SceneItemPrefix);
    fn obs_sceneitem_pos_canvas_read(dst: *mut vec2, v: *const vec2, item: *const SceneItemPrefix);
    fn obs_sceneitem_size_canvas_read(dst: *mut vec2, v: *const vec2, item: *const SceneItemPrefix);
}

/// The fields view of one live item.
fn view(item: *mut c_void) -> obs_scene_item_transform_update_fields {
    let mut fields = MaybeUninit::<obs_scene_item_transform_update_fields>::uninit();
    // SAFETY: the adapter writes every pointer of the view, and the caller
    // keeps the item alive.
    unsafe {
        obs_scene_item_transform_update_fields(item, fields.as_mut_ptr());
        fields.assume_init()
    }
}

/// The item fields the composition reads, through one view.
fn state_of(item: *mut c_void) -> State {
    let fields = view(item);
    // SAFETY: the adapter filled every pointer with a field of the same live
    // item, and nothing else writes it during the call.
    unsafe {
        State {
            crop: (*fields.crop).into(),
            bounds_crop: (*fields.bounds_crop).into(),
            last_size: Size::new(*fields.last_width, *fields.last_height),
            absolute_coordinates: *fields.absolute_coordinates,
            is_scene: *fields.is_scene,
            pos: (*fields.pos).into(),
            scale: (*fields.scale).into(),
            bounds: (*fields.bounds).into(),
            bounds_type: *fields.bounds_type,
            bounds_align: *fields.bounds_align,
            crop_to_bounds: *fields.crop_to_bounds,
            align: *fields.align,
            rot: *fields.rot,
        }
    }
}

/// One item's fields and the calls that leave the core.
struct Item {
    item: *mut c_void,
    /// The scene [`Host::lock`] took, for the matching [`Host::unlock`].
    locked: *mut c_void,
}

impl Item {
    fn new(item: *mut c_void) -> Self {
        Self {
            item,
            locked: ptr::null_mut(),
        }
    }

    /// `obs_sceneitem_pos_canvas_read(&dst, field, item)` or
    /// `obs_sceneitem_size_canvas_read(&dst, field, item)` of one item field.
    fn canvas_read(
        &mut self,
        read: unsafe extern "C" fn(*mut vec2, *const vec2, *const SceneItemPrefix),
        field: *mut vec2,
    ) -> Vec2 {
        let mut dst = vec2::default();
        // SAFETY: `field` is a field of the live item, `dst` a local, and
        // the seam reads the item's parent's canvas only.
        unsafe { read(&raw mut dst, field, self.item as *const SceneItemPrefix) };
        dst.into()
    }
}

impl Host for Item {
    fn state(&mut self) -> State {
        state_of(self.item)
    }

    fn apply(&mut self, computed: Computed) {
        let fields = view(self.item);
        // SAFETY: every pointer is a distinct writable field of the live
        // item, and this is the write the C did under the same lock.
        unsafe {
            ptr::write(fields.crop, computed.crop.into());
            ptr::write(fields.bounds_crop, computed.bounds_crop.into());
            ptr::write(fields.last_width, computed.last_size.width);
            ptr::write(fields.last_height, computed.last_size.height);
            ptr::write(
                fields.draw_transform,
                matrix4::from(computed.draw_transform),
            );
            ptr::write(fields.box_transform, matrix4::from(computed.box_transform));
            ptr::write(fields.output_scale, vec2::from(computed.output_scale));
            ptr::write(fields.box_scale, vec2::from(computed.box_scale));
        }
    }

    fn canvas_scale(&mut self) -> Vec2 {
        let mut dst = vec2::default();
        // SAFETY: `dst` is a local the seam writes once and the item is
        // live; the seam reads the item's parent's canvas only.
        unsafe {
            obs_sceneitem_scale_canvas_read(&raw mut dst, self.item as *const SceneItemPrefix)
        };
        dst.into()
    }

    fn pos_to_absolute(&mut self) -> Vec2 {
        let pos = view(self.item).pos;
        self.canvas_read(obs_sceneitem_pos_canvas_read, pos)
    }

    fn bounds_to_absolute(&mut self) -> Vec2 {
        let bounds = view(self.item).bounds;
        self.canvas_read(obs_sceneitem_size_canvas_read, bounds)
    }

    fn source_size(&mut self) -> Size {
        // SAFETY: the item is live; the adapters read its source and the
        // scene's dimensions, as the C did before locking.
        unsafe {
            Size::new(
                obs_scene_item_transform_update_source_width(self.item),
                obs_scene_item_transform_update_source_height(self.item),
            )
        }
    }

    // `c_long` is `i64` on 64-bit Unix and `i32` on Windows, so the widening
    // is a no-op on some targets only; an `#[expect]` would be unfulfilled
    // on the others.
    #[allow(
        clippy::useless_conversion,
        reason = "c_long is i64 on 64-bit Unix and i32 on Windows"
    )]
    fn defer_update(&mut self) -> i64 {
        // SAFETY: the item is live; the adapter loads the atomic.
        i64::from(unsafe { obs_scene_item_transform_update_defer_update(self.item) })
    }

    fn update_transform(&mut self) -> bool {
        // SAFETY: the item is live; the adapter loads the atomic.
        unsafe { obs_scene_item_transform_update_update_transform(self.item) }
    }

    fn clear_update_transform(&mut self) {
        // SAFETY: the item is live; the adapter stores to the atomic.
        unsafe { obs_scene_item_transform_update_clear_update_transform(self.item) };
    }

    fn lock(&mut self) {
        // SAFETY: the item is live; the adapter takes the parent's video
        // lock when it has a parent.
        self.locked = unsafe { obs_scene_item_transform_update_lock(self.item) };
    }

    fn unlock(&mut self) {
        // SAFETY: `locked` is what `lock` returned for this call, and nothing
        // else unlocks it.
        unsafe { obs_scene_item_transform_update_unlock(self.locked) };
        self.locked = ptr::null_mut();
    }

    fn signal(&mut self) {
        // SAFETY: the item is live; the adapter sends `item_transform` to its
        // parent after the lock is released.
        unsafe { obs_scene_item_transform_update_signal(self.item) };
    }

    fn log(&mut self, log: Log) {
        let step = match log {
            Log::Source => 0,
            Log::DrawTransform => 1,
            Log::BoxTransform => 2,
        };
        // SAFETY: the item is live; the adapter reads the dump's fields.
        unsafe { obs_scene_item_transform_update_log(self.item, step) };
    }
}

/// One scene's size and the one its last render saw.
struct SceneSize {
    scene: *mut c_void,
}

impl Scene for SceneSize {
    fn size(&mut self) -> Size {
        // SAFETY: the scene is live; the adapters call `scene_getwidth()` and
        // `scene_getheight()`.
        unsafe {
            Size::new(
                obs_scene_item_transform_update_scene_width(self.scene),
                obs_scene_item_transform_update_scene_height(self.scene),
            )
        }
    }

    fn last_size(&mut self) -> Size {
        let (mut width, mut height) = (0_u32, 0_u32);
        // SAFETY: both point to writable locals the adapter writes once.
        unsafe {
            obs_scene_item_transform_update_scene_last_size(
                self.scene,
                &raw mut width,
                &raw mut height,
            );
        }
        Size::new(width, height)
    }

    fn set_last_size(&mut self, size: Size) {
        // SAFETY: the scene is live and the adapter writes its two fields.
        unsafe {
            obs_scene_item_transform_update_scene_store_last_size(
                self.scene,
                size.width,
                size.height,
            );
        }
    }
}

/// `void update_item_transform(struct obs_scene_item *item, bool
/// update_tex)`: the item's transform, recomputed now.
///
/// # Safety
///
/// `item` must point to a live `struct obs_scene_item`. `update_tex` is the
/// caller's `update_tex`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn update_item_transform(item: *mut c_void, update_tex: bool) {
    // SAFETY: the caller guarantees a live item.
    port::update(&mut Item::new(item), update_tex);
}

/// `bool item_needs_transform_update(struct obs_scene_item *item, bool
/// scene_size_changed)`.
///
/// # Safety
///
/// `item` must point to a live `struct obs_scene_item`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn item_needs_transform_update(
    item: *mut c_void,
    scene_size_changed: bool,
) -> bool {
    // SAFETY: the caller guarantees a live item.
    port::needs_update(&mut Item::new(item), scene_size_changed)
}

/// `uint32_t calc_cx(const struct obs_scene_item *item, uint32_t width)`.
///
/// # Safety
///
/// `item` must point to a live `struct obs_scene_item`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn calc_cx(item: *const c_void, width: u32) -> u32 {
    // SAFETY: the caller guarantees a live item.
    port::cropped_width(&state_of(item.cast_mut()), width)
}

/// `uint32_t calc_cy(const struct obs_scene_item *item, uint32_t height)`.
///
/// # Safety
///
/// `item` must point to a live `struct obs_scene_item`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn calc_cy(item: *const c_void, height: u32) -> u32 {
    // SAFETY: the caller guarantees a live item.
    port::cropped_height(&state_of(item.cast_mut()), height)
}

/// `bool scene_size_changed(obs_scene_t *scene)`: whether the scene has a
/// size its last render has not seen.
///
/// # Safety
///
/// `scene` must point to a live `struct obs_scene`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn scene_size_changed(scene: *mut c_void) -> bool {
    // SAFETY: the caller guarantees a live scene.
    port::scene_size_changed(&mut SceneSize { scene })
}
