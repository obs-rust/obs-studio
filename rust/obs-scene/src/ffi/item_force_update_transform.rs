//! Opaque scene items: the flag is reached through the layout-checked state
//! prefix, and the rebuild through a C adapter over the scene's static helper.
use super::item_state_getters::SceneItemPrefix;
use crate::item_force_update_transform::{self, ForcedTransform};
use core::ffi::c_void;
use core::ptr::{self, NonNull};
use core::sync::atomic::{AtomicBool, Ordering};

unsafe extern "C" {
    fn obs_sceneitem_force_update_item_transform(item: *mut SceneItemPrefix, update_tex: bool);
}

struct Item(NonNull<SceneItemPrefix>);
impl ForcedTransform for Item {
    fn take_pending(&self) -> bool {
        // SAFETY: a live item. AtomicBool has bool's size and alignment, and
        // from_ptr borrows only this field, which every access touches
        // atomically; SeqCst matches os_atomic_set_bool's exchange.
        let flag =
            unsafe { AtomicBool::from_ptr(ptr::addr_of_mut!((*self.0.as_ptr()).update_transform)) };
        flag.swap(false, Ordering::SeqCst)
    }
    fn update_transform(&self) {
        // SAFETY: the same live item; C runs update_item_transform(item, false).
        unsafe { obs_sceneitem_force_update_item_transform(self.0.as_ptr(), false) };
    }
}

/// Rebuild a pending transform now. NULL is silently ignored, as in C.
///
/// # Safety
/// A non-null item must remain live for the call, as in the original C API.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_sceneitem_force_update_transform(item: *mut c_void) {
    item_force_update_transform::force(NonNull::new(item.cast()).map(Item).as_ref());
}
