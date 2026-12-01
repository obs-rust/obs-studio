//! `obs_sceneitem_save`, `sceneitem_restore` and `obs_sceneitems_add` over
//! the private adapter `libobs/obs-sceneitem-save-add-fields.c.h`, which
//! keeps `scene_save_item()`, `scene_load_item()` and
//! `obs_data_array_enum()` in C. No layout is mirrored.
use crate::sceneitem_save_add::{self, AddItems, Restore, Save};
use core::ffi::c_void;
use core::ptr;

/// `void (*cb)(obs_data_t *data, void *param)` of `obs_data_array_enum()`.
type EnumCallback = unsafe extern "C" fn(data: *mut c_void, param: *mut c_void);

unsafe extern "C" {
    fn obs_sceneitem_save_item(array: *mut c_void, item: *mut c_void, backup_group: *mut c_void);
    fn obs_sceneitems_add_load(scene: *mut c_void, item_data: *mut c_void);
    fn obs_sceneitems_add_enum(array: *mut c_void, cb: Option<EnumCallback>, param: *mut c_void);
}

/// The item and array as the caller of `obs_sceneitem_save()` passed them.
struct SaveRequest {
    item: *mut c_void,
    arr: *mut c_void,
}

impl Save for SaveRequest {
    fn save_item(&self) {
        // SAFETY: passed on unchanged with a NULL backup group, as the
        // original does; scene_save_item() takes the item as live (the
        // caller of obs_sceneitem_save() guarantees it) and a NULL array
        // keeps nothing.
        unsafe { obs_sceneitem_save_item(self.arr, self.item, ptr::null_mut()) }
    }
}

/// The scene `sceneitem_restore()` got as its `vp`.
struct RestoreRequest {
    scene: *mut c_void,
}

/// One element of the array, as `obs_data_array_enum()` hands it over.
#[derive(Clone, Copy)]
struct Data(*mut c_void);

impl Restore for RestoreRequest {
    type Data = Data;

    fn load_item(&self, data: Data) {
        // SAFETY: passed on unchanged, as the original does; the element is
        // live for the call (the array holds it) and the scene is the one
        // obs_sceneitems_add() was given.
        unsafe { obs_sceneitems_add_load(self.scene, data.0) }
    }
}

/// The scene and array as the caller of `obs_sceneitems_add()` passed them.
struct AddRequest {
    scene: *mut c_void,
    data: *mut c_void,
}

impl AddItems for AddRequest {
    fn enum_restore(&self) {
        // SAFETY: obs_data_array_enum() skips a NULL array and otherwise
        // takes it as live, as the caller of obs_sceneitems_add()
        // guarantees; it hands each element to sceneitem_restore() with the
        // scene as passed.
        unsafe { obs_sceneitems_add_enum(self.data, Some(sceneitem_restore), self.scene) }
    }
}

/// `obs_sceneitem_save(item, arr)`. `EXPORT` in `obs.h`
/// (`rust-exports.d`).
///
/// # Safety
/// As the original: `item` is live; `arr` is NULL or live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_sceneitem_save(item: *mut c_void, arr: *mut c_void) {
    sceneitem_save_add::save(&SaveRequest { item, arr });
}

/// `sceneitem_restore(data, vp)`: the callback `obs_sceneitems_add()` hands
/// `obs_data_array_enum()`. Not `EXPORT` in C (`rust-hidden.d`).
///
/// # Safety
/// As the original: `data` is a live element and `vp` the scene it loads
/// into.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sceneitem_restore(data: *mut c_void, vp: *mut c_void) {
    sceneitem_save_add::restore(&RestoreRequest { scene: vp }, Data(data));
}

/// `obs_sceneitems_add(scene, data)`. `EXPORT` in `obs.h`
/// (`rust-exports.d`).
///
/// # Safety
/// As the original: `data` is NULL or live; `scene` is live whenever an
/// element finds its source.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_sceneitems_add(scene: *mut c_void, data: *mut c_void) {
    sceneitem_save_add::add_items(&AddRequest { scene, data });
}
