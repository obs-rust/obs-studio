//! Opaque scene items: C keeps the reference counter's layout, width and
//! atomic, and every field the destroy frees
//! (`libobs/obs-sceneitem-release-fields.c.h`). The item's Rust state
//! ([`super::item_state`], #7704) is freed just before the item.
use crate::item_release::{self, Step};
use core::ffi::{c_long, c_void};
use core::ptr::NonNull;

unsafe extern "C" {
    fn obs_sceneitem_release_decrement(item: *mut c_void) -> c_long;
    fn obs_sceneitem_destroy_has(item: *const c_void, step: u32) -> bool;
    fn obs_sceneitem_destroy_step(item: *mut c_void, step: u32);
}

struct Item(NonNull<c_void>);

impl item_release::Item for Item {
    fn decrement(&self) -> c_long {
        // SAFETY: constructed only after NULL validation; the caller holds a
        // reference, so the item is live. C performs the original
        // os_atomic_dec_long on `ref`.
        unsafe { obs_sceneitem_release_decrement(self.0.as_ptr()) }
    }

    fn has(&self, step: Step) -> bool {
        // SAFETY: asked only during the destroy, before `Step::Free`, while
        // the item is still allocated; C reads the one field.
        unsafe { obs_sceneitem_destroy_has(self.0.as_ptr(), step as u32) }
    }

    fn run(&self, step: Step) {
        if step == Step::Free {
            // SAFETY: the item's last reference is gone and it is not freed
            // yet; its state goes just before it (#7704).
            unsafe { super::item_state::destroy(self.0.as_ptr()) };
        }
        // SAFETY: the count reached 0, so this call owns the item; the core
        // runs each step once, in order, and nothing after `Step::Free`.
        unsafe { obs_sceneitem_destroy_step(self.0.as_ptr(), step as u32) };
    }
}

/// Release one reference to a scene item, destroying it at the last; NULL is
/// a no-op.
///
/// # Safety
/// A non-null item must be a live scene item the caller holds a reference
/// to, as in the original C API.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_sceneitem_release(item: *mut c_void) {
    item_release::release(NonNull::new(item).map(Item).as_ref());
}
