//! `obs_scene_add` over the private adapter `libobs/obs-scene-add-fields.c.h`,
//! which keeps `obs_scene_add_internal()` and the `"item_add"` signal's
//! calldata and routing in C. No layout is mirrored.
use crate::scene_add::{self, Add};
use core::ffi::c_void;
use core::ptr::{self, NonNull};

unsafe extern "C" {
    fn obs_scene_add_attach(
        scene: *mut c_void,
        source: *mut c_void,
        insert_after: *mut c_void,
        id: i64,
    ) -> *mut c_void;
    fn obs_scene_add_signal(scene: *mut c_void, item: *mut c_void);
    fn obs_scene_add_release(item: *mut c_void);
}

/// A new, non-NULL scene item.
#[derive(Clone, Copy)]
struct Item(NonNull<c_void>);

/// The scene and source as the caller passed them, NULL included.
struct Request {
    scene: *mut c_void,
    source: *mut c_void,
}

impl Add for Request {
    type Item = Item;

    fn add_internal(&self) -> Option<Item> {
        // SAFETY: the scene and source are passed on unchanged, as the
        // original does; obs_scene_add_internal() checks both for NULL and
        // otherwise takes them as live, as the caller of obs_scene_add()
        // guarantees.
        let item = unsafe { obs_scene_add_attach(self.scene, self.source, ptr::null_mut(), 0) };
        NonNull::new(item).map(Item)
    }

    fn signal_item_add(&self, item: Item) {
        // SAFETY: obs_scene_add_internal() returned an item, so the scene is
        // non-NULL and live, and the reference it gave keeps the item alive.
        unsafe { obs_scene_add_signal(self.scene, item.0.as_ptr()) }
    }

    fn release(&self, item: Item) {
        // SAFETY: the reference obs_scene_add_internal() gave; the core does
        // not touch the item after it.
        unsafe { obs_scene_add_release(item.0.as_ptr()) }
    }
}

/// `obs_scene_add(scene, source)`: the new item, or NULL. `EXPORT` in
/// `obs.h` (`rust-exports.d`). As in C, the answer comes without a reference:
/// another thread that removes the item can free it before the caller looks.
///
/// # Safety
/// As the original: `scene` and `source` are each NULL or live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_scene_add(scene: *mut c_void, source: *mut c_void) -> *mut c_void {
    scene_add::add(&Request { scene, source }).map_or(ptr::null_mut(), |item| item.0.as_ptr())
}
