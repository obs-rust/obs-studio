//! `move_active_child()` and `obs_sceneitem_move_hotkeys()` of
//! `obs-scenes-move-item-state.c.h` (#7287): the item state that follows an
//! item into another scene, which `obs_scene_reorder_items2()`,
//! `obs_sceneitem_group_add_item()`, `obs_sceneitem_group_remove_item()` and
//! `obs_scene_insert_group()` move along with the item.
//!
//! - [`move_active_child`]: when the item really changes scene and holds an
//!   active reference, its source becomes an active child of the new scene's
//!   source before the old scene's source lets it go, so a source that stays
//!   on screen never drops to zero (obsproject/obs-studio#9961). A missing
//!   scene on either side is skipped.
//! - [`move_hotkeys`]: the item's visibility hotkey pair is saved and
//!   unregistered, registered again under the new scene (`init_hotkeys()`,
//!   with the item source's name), and the saved bindings are loaded into the
//!   new pair; then both saved arrays are released.
//!
//! The safe core decides and orders the calls; C keeps the fields, the
//! active-child calls, the hotkey calls and `init_hotkeys()` behind
//! [`MoveItemState`]. No intentional differences.

use crate::item_order;
use core::ffi::c_long;

/// The fields and calls of the two steps.
pub trait MoveItemState {
    /// A scene (compared by identity).
    type Scene: Copy + PartialEq;
    /// A scene item.
    type Item: Copy;
    /// A source.
    type Source: Copy;
    /// A hotkey pair id.
    type Pair: Copy;
    /// A saved binding array (may be NULL).
    type Array: Copy;
    /// A source name, passed through.
    type Name: Copy;

    /// `os_atomic_load_long(&item->active_refs)`.
    fn active_refs(&mut self, item: Self::Item) -> c_long;
    /// `scene->source`.
    fn scene_source(&mut self, scene: Self::Scene) -> Self::Source;
    /// `item->source`.
    fn item_source(&mut self, item: Self::Item) -> Self::Source;
    /// `obs_source_add_active_child(parent, child)` (its answer unused).
    fn add_active_child(&mut self, parent: Self::Source, child: Self::Source);
    /// `obs_source_remove_active_child(parent, child)`.
    fn remove_active_child(&mut self, parent: Self::Source, child: Self::Source);

    /// `item->toggle_visibility`.
    fn toggle_visibility(&mut self, item: Self::Item) -> Self::Pair;
    /// `obs_hotkey_pair_save(pair, &data0, &data1)` with both NULL first.
    fn pair_save(&mut self, pair: Self::Pair) -> (Self::Array, Self::Array);
    /// `obs_hotkey_pair_unregister(pair)`.
    fn pair_unregister(&mut self, pair: Self::Pair);
    /// `obs_source_get_name(source)`.
    fn source_name(&mut self, source: Self::Source) -> Self::Name;
    /// `init_hotkeys(parent, item, name)`, which sets the item's new pair.
    fn init_hotkeys(&mut self, parent: Self::Scene, item: Self::Item, name: Self::Name);
    /// `obs_hotkey_pair_load(pair, data0, data1)`.
    fn pair_load(&mut self, pair: Self::Pair, data0: Self::Array, data1: Self::Array);
    /// `obs_data_array_release(array)`.
    fn array_release(&mut self, array: Self::Array);
}

/// `move_active_child(from, to, item)`; `None` is a NULL scene.
pub fn move_active_child<T: MoveItemState>(
    t: &mut T,
    from: Option<T::Scene>,
    to: Option<T::Scene>,
    item: T::Item,
) {
    if !item_order::moves_scene(&from, &to) {
        return;
    }

    if !item_order::item_active(t.active_refs(item)) {
        return;
    }

    if let Some(to) = to {
        let parent = t.scene_source(to);
        let child = t.item_source(item);
        t.add_active_child(parent, child);
    }
    if let Some(from) = from {
        let parent = t.scene_source(from);
        let child = t.item_source(item);
        t.remove_active_child(parent, child);
    }
}

/// `obs_sceneitem_move_hotkeys(parent, item)`.
pub fn move_hotkeys<T: MoveItemState>(t: &mut T, parent: T::Scene, item: T::Item) {
    // The original reads the pair field for each call.
    let pair = t.toggle_visibility(item);
    let (data0, data1) = t.pair_save(pair);
    let pair = t.toggle_visibility(item);
    t.pair_unregister(pair);

    let source = t.item_source(item);
    let name = t.source_name(source);
    t.init_hotkeys(parent, item, name);
    let pair = t.toggle_visibility(item);
    t.pair_load(pair, data0, data1);

    t.array_release(data0);
    t.array_release(data1);
}
