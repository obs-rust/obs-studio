//! `obs_sceneitem_set_order_position()` over the seams of
//! `obs_sceneitem_set_order()` ([`super::item_set_order`]: parent field,
//! scene reference, full lock, links, and the `detach_sceneitem()`,
//! `attach_sceneitem()` and `signal_reorder()` adapters of
//! `obs-scene-item-set-order-fields.c.h`), plus the scene's head read
//! through `obs_scene_item_order_position_first()`
//! (`obs-scene-item-order-position-fields.c.h`). `struct obs_scene_item`
//! stays opaque.
use super::item_set_order::Live;
use crate::item_set_order_position::{self, SetOrderPositionScene};
use core::ffi::{c_int, c_void};
use core::ptr::NonNull;

unsafe extern "C" {
    fn obs_scene_item_order_position_first(scene: *const c_void) -> *mut c_void;
}

impl SetOrderPositionScene for Live {
    fn first(&mut self, scene: NonNull<c_void>) -> Option<NonNull<c_void>> {
        // SAFETY: the core holds a reference to the scene and its full lock.
        NonNull::new(unsafe { obs_scene_item_order_position_first(scene.as_ptr()) })
    }
}

/// Move `item` to `position`, counted from the bottom of its parent scene.
///
/// # Safety
/// A non-null item must be readable and, when it has a parent, linked in
/// that scene's list, as in C.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_sceneitem_set_order_position(item: *mut c_void, position: c_int) {
    item_set_order_position::set_order_position(&mut Live, NonNull::new(item), position);
}
