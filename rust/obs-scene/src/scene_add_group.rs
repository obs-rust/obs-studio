//! `obs_scene_add_group`, `obs_scene_add_group2` and
//! `obs_scene_insert_group2` of `obs-scene-add-group.c.h`: the public
//! entries that create a group in a scene (the frontend's "Group Selected
//! Items" and "Add Group", obs-websocket, scripts and plugins).
//!
//! All three are thin wrappers over `obs_scene_insert_group()`. The safe core
//! decides which of the original's steps run and in what order; C keeps
//! `obs_scene_insert_group()` (the NULL scene check, the refused items, the
//! group's creation, the move and its `"item_add"`) and the static
//! `signal_refresh()` of `obs-scene.c.h` behind [`InsertGroup`]. No entry
//! checks its arguments, as in C: a NULL scene, name or array goes on to
//! `obs_scene_insert_group()` unchanged.

/// The steps of the three entries, for one scene and name as the caller
/// passed them (either may be NULL).
pub trait InsertGroup {
    /// A new group item.
    type Item: Copy;
    /// The caller's `items` and `count`, passed on unchanged.
    type Items: Copy;
    /// `obs_scene_insert_group(scene, name, items, count)`, with `NULL, 0`
    /// for `None`: the new group item, or `None` when it returned NULL (a
    /// NULL scene, an item of another scene or a group among the items).
    fn insert_group(&self, items: Option<Self::Items>) -> Option<Self::Item>;
    /// `signal_refresh(scene)`: `"refresh"` on the scene's source with the
    /// scene in a fixed 128-byte calldata stack.
    fn signal_refresh(&self);
}

/// `obs_scene_add_group(scene, name)`: `obs_scene_insert_group(scene, name,
/// NULL, 0)`, never followed by `"refresh"`.
pub fn add_group<T: InsertGroup>(call: &T) -> Option<T::Item> {
    call.insert_group(None)
}

/// `obs_scene_add_group2(scene, name, signal)`:
/// `obs_scene_insert_group2(scene, name, NULL, 0, signal)`.
pub fn add_group2<T: InsertGroup>(call: &T, signal: bool) -> Option<T::Item> {
    insert_group2(call, None, signal)
}

/// `obs_scene_insert_group2(scene, name, items, count, signal)`: the group
/// item from `obs_scene_insert_group()`, then `"refresh"` only when `signal`
/// is true and an item came back.
pub fn insert_group2<T: InsertGroup>(
    call: &T,
    items: Option<T::Items>,
    signal: bool,
) -> Option<T::Item> {
    let item = call.insert_group(items);
    if signal && item.is_some() {
        call.signal_refresh();
    }
    item
}
