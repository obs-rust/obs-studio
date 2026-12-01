//! `obs_sceneitem_save`, `sceneitem_restore` and `obs_sceneitems_add` of
//! `obs-sceneitem-save-add.c.h`: the pair that copies scene items out to an
//! `obs_data_array_t` and back in (the frontend's scene-item paste).
//!
//! The safe core decides which of the original's steps run and in what
//! order; C keeps `scene_save_item()` and `scene_load_item()` (static in
//! `obs-scene.c.h`, where `scene_save()` and `scene_load()` call them too)
//! and `obs_data_array_enum()` behind [`Save`], [`Restore`] and
//! [`AddItems`]. Neither entry checks its arguments, as in C: a NULL item,
//! scene or array goes on to those helpers unchanged.

/// The step of `obs_sceneitem_save()`, for one item and array as the caller
/// passed them.
pub trait Save {
    /// `scene_save_item(arr, item, NULL)`: appends the item's settings to
    /// the array (for a group, each child first, marked as a backup).
    fn save_item(&self);
}

/// `obs_sceneitem_save(item, arr)`.
pub fn save<T: Save>(call: &T) {
    let _ = call;
    todo!("#6045 GREEN")
}

/// The step of `sceneitem_restore()`, for the scene passed as its `vp`.
pub trait Restore {
    /// One element of the array (an `obs_data_t`).
    type Data: Copy;
    /// `scene_load_item(scene, data)`: the element as a new item at the end
    /// of the scene, announced with `"item_add"`; nothing for a group
    /// backup or an element whose source is missing.
    fn load_item(&self, data: Self::Data);
}

/// `sceneitem_restore(data, vp)`, the callback `obs_sceneitems_add()` hands
/// `obs_data_array_enum()`.
pub fn restore<T: Restore>(call: &T, data: T::Data) {
    let _ = (call, data);
    todo!("#6045 GREEN")
}

/// The step of `obs_sceneitems_add()`, for one scene and array as the caller
/// passed them.
pub trait AddItems {
    /// `obs_data_array_enum(data, sceneitem_restore, scene)`: [`restore`]
    /// for each element in array order; nothing for a NULL array.
    fn enum_restore(&self);
}

/// `obs_sceneitems_add(scene, data)`.
pub fn add_items<T: AddItems>(call: &T) {
    let _ = call;
    todo!("#6045 GREEN")
}
