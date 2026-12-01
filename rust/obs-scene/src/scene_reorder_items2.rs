//! `obs_scene_reorder_items2` of `obs-scene-reorder-items2.c.h`: relink a
//! scene, and the groups in it, in the order the source list's drag and drop
//! gives (`SourceTree`), moving items into, out of and between groups while
//! keeping where they are drawn. Scripts and plugins call it through
//! `obs.h`.
//!
//! The safe core decides the order of the original's steps; C keeps the
//! order array, the items' and scenes' fields (the list links included), the
//! scenes' references and locks, the recursion check and its warning, the
//! order check, the parent-group lookup, the group transforms, the hotkey
//! moves, the active-child moves, the group resize and the signal behind
//! [`Reorder`].

/// The steps of `obs_scene_reorder_items2()`, for a non-NULL scene and a
/// non-empty order.
pub trait Reorder {
    /// A scene item.
    type Item: Copy;
    /// A scene.
    type Scene: Copy + PartialEq;

    /// `item_order[index].group`, read again each time the original reads
    /// it; `None` for NULL.
    fn entry_group(&self, index: usize) -> Option<Self::Item>;
    /// `item_order[index].item`, read again each time the original reads
    /// it; `None` for NULL.
    fn entry_item(&self, index: usize) -> Option<Self::Item>;
    /// `item->is_group`.
    fn is_group(&self, item: Self::Item) -> bool;
    /// `item->source->context.data`: a group item's own scene.
    fn group_scene(&self, group: Self::Item) -> Self::Scene;
    /// `item->parent`; `None` for NULL.
    fn parent(&self, item: Self::Item) -> Option<Self::Scene>;
    /// `move_would_recurse(to, item)`: moving `item` into `to` would make a
    /// scene contain itself.
    fn would_recurse(&self, to: Self::Scene, item: Self::Item) -> bool;
    /// The `LOG_WARNING` "Not reordering: '%s' cannot go into group '%s',
    /// which it contains" with the names of the item's and the group's
    /// sources.
    fn warn_recursion(&self, item: Self::Item, group: Self::Item);
    /// `obs_scene_get_ref(scene)`: a new strong reference, `None` when the
    /// scene is being destroyed.
    fn get_ref(&self, scene: Self::Scene) -> Option<Self::Scene>;
    /// `obs_scene_addref(scene)`.
    fn addref(&self, scene: Self::Scene);
    /// `obs_scene_release(scene)`.
    fn release(&self, scene: Self::Scene);
    /// `full_lock(scene)`: its video mutex, then its audio mutex.
    fn lock(&self, scene: Self::Scene);
    /// `full_unlock(scene)`: its audio mutex, then its video mutex.
    fn unlock(&self, scene: Self::Scene);
    /// `sceneitems_check2(scene, item_order, item_order_size) ==
    /// OBS_SCENE_ITEM_ORDER_APPLY`: the order differs from the scene's
    /// (and, on the Rust check, lists the scene's items, each once).
    fn order_applies(&self, scene: Self::Scene) -> bool;
    /// `get_sceneitem_parent_group(scene, item)`: the group item of `scene`
    /// whose scene is the item's parent; `None` for a group item or a
    /// top-level item.
    fn parent_group(&self, scene: Self::Scene, item: Self::Item) -> Option<Self::Item>;
    /// `remove_group_transform(group, item)` (nothing for a NULL group).
    fn remove_group_transform(&self, group: Option<Self::Item>, item: Self::Item);
    /// `scene->first_item`; `None` for NULL.
    fn first_item(&self, scene: Self::Scene) -> Option<Self::Item>;
    /// `scene->first_item = item` (NULL for `None`).
    fn set_first_item(&self, scene: Self::Scene, item: Option<Self::Item>);
    /// `obs_scene_item_order_in_group_run(item_order, item_order_size, head,
    /// index)`: the entry at `index` (if any) goes into the group of the
    /// entry at `head`.
    fn in_group_run(&self, head: usize, index: usize) -> bool;
    /// `obs_sceneitem_move_hotkeys(parent, item)`: the item's show/hide
    /// hotkeys registered again by `parent`'s source, bindings kept.
    fn move_hotkeys(&self, parent: Self::Scene, item: Self::Item);
    /// `obs_scene_is_group(scene)`.
    fn scene_is_group(&self, scene: Self::Scene) -> bool;
    /// `item->prev = prev` (NULL for `None`).
    fn set_prev(&self, item: Self::Item, prev: Option<Self::Item>);
    /// `item->next = next` (NULL for `None`).
    fn set_next(&self, item: Self::Item, next: Option<Self::Item>);
    /// `item->parent = scene`.
    fn set_parent(&self, item: Self::Item, scene: Self::Scene);
    /// `move_active_child(from, to, item)` (`from` NULL for `None`).
    fn move_active_child(&self, from: Option<Self::Scene>, to: Self::Scene, item: Self::Item);
    /// `apply_group_transform(item, group)` (`group` NULL for `None`).
    fn apply_group_transform(&self, item: Self::Item, group: Option<Self::Item>);
    /// `resize_group(group, false)`.
    fn resize_group(&self, group: Self::Item);
    /// `signal_reorder(scene->first_item)`: `"reorder"` on the first item's
    /// parent, in a fixed 128-byte calldata stack.
    fn signal_reorder(&self, scene: Self::Scene);
}

/// `obs_scene_reorder_items2(scene, item_order, item_order_size)`: `false`
/// for a NULL scene, an empty order (`size` 0 or `has_order` false), a move
/// into a group its item contains, a dying scene or an order the check does
/// not apply; otherwise the relinked scene, and `true`.
pub fn reorder_items2<T: Reorder>(
    t: &T,
    scene: Option<T::Scene>,
    has_order: bool,
    size: usize,
) -> bool {
    let _ = (t, scene, has_order, size);
    todo!("obs_scene_reorder_items2 (#6064)")
}
