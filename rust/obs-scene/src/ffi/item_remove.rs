//! `obs_sceneitem_remove` over the private adapter
//! `libobs/obs-sceneitem-remove-fields.c.h`, which keeps the item's fields,
//! the scene's locks, `obs_sceneitem_remove_internal()` and the release in C.
//! No layout is mirrored.
use super::item_parent_getter::peek;
use crate::item_remove::{self, Remove};
use core::ffi::c_void;
use core::ptr::NonNull;

unsafe extern "C" {
    fn obs_sceneitem_remove_removed(item: *mut c_void) -> bool;
    fn obs_sceneitem_remove_lock(scene: *mut c_void);
    fn obs_sceneitem_remove_detach(item: *mut c_void);
    fn obs_sceneitem_remove_unlock(scene: *mut c_void);
    fn obs_sceneitem_remove_release(item: *mut c_void);
}

/// The item's parent scene as the adapter returned it.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Scene(NonNull<c_void>);

/// A live, non-NULL scene item.
struct Item(NonNull<c_void>);

impl Item {
    fn ptr(&self) -> *mut c_void {
        self.0.as_ptr()
    }
}

// SAFETY (every call below): the item is live for the call, as the caller
// of obs_sceneitem_remove() guarantees, and the scene is the item's parent
// the adapter just read, passed on unchanged as the original does. The
// caller keeps that scene alive too. The release is the last call: nothing touches the item after it.
impl Remove for Item {
    type Scene = Scene;

    fn removed(&self) -> bool {
        // SAFETY: see the impl.
        unsafe { obs_sceneitem_remove_removed(self.ptr()) }
    }

    fn parent(&self) -> Option<Scene> {
        // SAFETY: see the impl.
        NonNull::new(unsafe { peek(self.ptr()) }).map(Scene)
    }

    fn lock(&self, scene: Scene) {
        // SAFETY: see the impl.
        unsafe { obs_sceneitem_remove_lock(scene.0.as_ptr()) }
    }

    fn remove_internal(&self) {
        // SAFETY: see the impl.
        unsafe { obs_sceneitem_remove_detach(self.ptr()) }
    }

    fn unlock(&self, scene: Scene) {
        // SAFETY: see the impl; the scene is the one locked.
        unsafe { obs_sceneitem_remove_unlock(scene.0.as_ptr()) }
    }

    fn release(&self) {
        // SAFETY: see the impl.
        unsafe { obs_sceneitem_remove_release(self.ptr()) }
    }
}

/// `obs_sceneitem_remove(item)`: a NULL item does nothing. `EXPORT` in
/// `obs.h` (`rust-exports.d`).
///
/// # Safety
/// As the original: `item` is NULL or a scene item that stays alive for the
/// call, as does the scene it is in. An item that another thread can remove
/// needs a reference of the caller's own (`obs_sceneitem_addref()`).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_sceneitem_remove(item: *mut c_void) {
    if let Some(item) = NonNull::new(item) {
        item_remove::remove(&Item(item));
    }
}
