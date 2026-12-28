//! `duplicate_item_data()` of `obs-scenes-duplicate-item-data.c.h` (#7262):
//! one scene item's state copied onto another, for `obs_scene_duplicate()`
//! (no hotkeys, no deferred update) and `obs_sceneitem_group_ungroup()`
//! (hotkeys and a deferred update).
//!
//! It reads the destination's parent scene first; hides the destination
//! (`obs_sceneitem_set_visibility(dst, false)`) when the user hid the
//! source item, and leaves it alone otherwise; copies the plain fields
//! (selection, position, rotation, scale and its canvas reference,
//! alignment, last size, output scale, scale filter, blending, box and draw
//! transforms, bounds and bounds crop); duplicates the show, then the hide
//! transition as a private copy under the same name, sets it on the
//! destination and releases it (a missing one is skipped, a NULL copy is
//! set and released as NULL); copies both durations; when asked, and only
//! for a destination scene that is not private (read only when asked),
//! saves the source item's hotkey pair, loads it into the destination's,
//! names that pair `libobs.show_scene_item.<dst id>` /
//! `libobs.hide_scene_item.<dst id>` and releases the two saved arrays;
//! sets the crop and the lock through their public setters; sets
//! `update_transform` when the texture update is deferred; and applies the
//! source item's private settings last.
//!
//! The safe core decides the order and builds the names. C keeps the items'
//! fields, the setters, the transition duplicate, the hotkey calls and
//! `obs_data_apply()` behind [`ItemData`].
//!
//! Intentional difference: the original reads the source item's transition
//! with no lock and no reference, and `obs_scene_duplicate()` copies outside
//! the scene's lock, so another thread that replaces the transition could
//! release its last reference during the duplicate (#7783). Here
//! [`ItemData::transition`] gives a reference, read under the lock the
//! setter swaps the slot under, released after the copy is set.

/// The fields and calls of the copy.
pub trait ItemData {
    /// A scene item.
    type Item: Copy;
    /// A scene.
    type Scene: Copy;
    /// A transition source; NULL is `None`.
    type Transition: Copy;
    /// A binding array a hotkey save gave (NULL passes on unchanged).
    type Array: Copy;

    /// `dst->parent`.
    fn parent(&mut self, item: Self::Item) -> Self::Scene;
    /// `os_atomic_load_bool(&item->user_visible)`.
    fn user_visible(&mut self, item: Self::Item) -> bool;
    /// `obs_sceneitem_set_visibility(item, false)`.
    fn hide(&mut self, item: Self::Item);
    /// The plain field copies, `dst->selected = src->selected` to
    /// `dst->bounds_crop = src->bounds_crop`.
    fn copy_fields(&mut self, dst: Self::Item, src: Self::Item);
    /// A reference to `item->show_transition` or `item->hide_transition`,
    /// taken under the parent's video lock; [`ItemData::release_transition`]
    /// gives it back.
    fn transition(&mut self, item: Self::Item, show: bool) -> Option<Self::Transition>;
    /// `obs_source_duplicate(t, obs_source_get_name(t), true)`.
    fn duplicate_transition(&mut self, t: Self::Transition) -> Option<Self::Transition>;
    /// `obs_sceneitem_set_transition(item, show, t)`.
    fn set_transition(&mut self, item: Self::Item, show: bool, t: Option<Self::Transition>);
    /// `obs_source_release(t)`.
    fn release_transition(&mut self, t: Option<Self::Transition>);
    /// `dst->show_transition_duration` and `dst->hide_transition_duration`
    /// from the source item's.
    fn copy_durations(&mut self, dst: Self::Item, src: Self::Item);
    /// `scene->source->context.private`.
    fn scene_private(&mut self, scene: Self::Scene) -> bool;
    /// `obs_hotkey_pair_save(src->toggle_visibility, &data0, &data1)`.
    fn save_hotkeys(&mut self, src: Self::Item) -> (Self::Array, Self::Array);
    /// `obs_hotkey_pair_load(dst->toggle_visibility, data0, data1)`.
    fn load_hotkeys(&mut self, dst: Self::Item, data0: Self::Array, data1: Self::Array);
    /// `dst->id`.
    fn item_id(&mut self, item: Self::Item) -> i64;
    /// `obs_hotkey_pair_set_names(dst->toggle_visibility, show, hide)`.
    fn set_hotkey_names(&mut self, dst: Self::Item, show: &[u8], hide: &[u8]);
    /// `obs_data_array_release(array)`.
    fn release_array(&mut self, array: Self::Array);
    /// `obs_sceneitem_set_crop(dst, &src->crop)`.
    fn copy_crop(&mut self, dst: Self::Item, src: Self::Item);
    /// `obs_sceneitem_set_locked(dst, src->locked)`.
    fn copy_locked(&mut self, dst: Self::Item, src: Self::Item);
    /// `os_atomic_set_bool(&item->update_transform, true)`.
    fn defer_update(&mut self, item: Self::Item);
    /// `obs_data_apply(dst->private_settings, src->private_settings)`.
    fn apply_private_settings(&mut self, dst: Self::Item, src: Self::Item);
}

/// `libobs.<side>_scene_item.<id>`, what `"%" PRIi64` prints.
pub fn hotkey_name(side: &[u8], id: i64) -> Vec<u8> {
    let mut name = b"libobs.".to_vec();
    name.extend_from_slice(side);
    name.extend_from_slice(b"_scene_item.");
    name.extend_from_slice(id.to_string().as_bytes());
    name
}

fn copy_transition<T: ItemData>(t: &mut T, dst: T::Item, src: T::Item, show: bool) {
    if let Some(from) = t.transition(src, show) {
        let copy = t.duplicate_transition(from);
        t.set_transition(dst, show, copy);
        t.release_transition(copy);
        t.release_transition(Some(from));
    }
}

/// `duplicate_item_data(dst, src, defer_texture_update, duplicate_hotkeys)`.
pub fn duplicate_item_data<T: ItemData>(
    t: &mut T,
    dst: T::Item,
    src: T::Item,
    defer_texture_update: bool,
    duplicate_hotkeys: bool,
) {
    let dst_scene = t.parent(dst);

    if !t.user_visible(src) {
        t.hide(dst);
    }

    t.copy_fields(dst, src);

    copy_transition(t, dst, src, true);
    copy_transition(t, dst, src, false);
    t.copy_durations(dst, src);

    if duplicate_hotkeys && !t.scene_private(dst_scene) {
        let (data0, data1) = t.save_hotkeys(src);
        t.load_hotkeys(dst, data0, data1);

        // Fix scene item ID
        let id = t.item_id(dst);
        let show = hotkey_name(b"show", id);
        let hide = hotkey_name(b"hide", id);
        t.set_hotkey_names(dst, &show, &hide);

        t.release_array(data0);
        t.release_array(data1);
    }

    t.copy_crop(dst, src);
    t.copy_locked(dst, src);

    if defer_texture_update {
        t.defer_update(dst);
    }

    t.apply_private_settings(dst, src);
}
