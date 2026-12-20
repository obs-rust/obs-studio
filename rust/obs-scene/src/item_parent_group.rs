//! `get_sceneitem_parent_group()` of `obs-sceneitem-parent-group.c.h`
//! (#7222): the group item of a scene whose sub-scene is a given item's
//! parent. `obs_sceneitem_get_group()` (through
//! `obs_sceneitem_parent_group_lookup()`) and `obs_scene_reorder_items2()`
//! run it with the scene's full lock held.
//!
//! An item that is itself a group has no parent group (no item is read).
//! Otherwise the walk goes from the scene's first item along `next` and
//! returns the first item whose `is_group` is set and whose source's
//! `context.data` (its sub-scene) equals the item's `parent`, read again for
//! each group. A non-group's source is never read, so it may be NULL. The
//! `removed` flag is not consulted, and a NULL parent matches a group whose
//! context is NULL (both characterized by `test_sceneitem_get_group`).
//!
//! The safe core decides the order; C keeps the items' and scene's layout
//! behind [`ParentGroup`]. No intentional differences.

/// The fields the walk reads.
pub trait ParentGroup {
    /// A scene item (borrowed, never NULL).
    type Item: Copy;
    /// A scene as the walk compares it: an item's `parent` or a group's
    /// sub-scene (`source->context.data`), possibly NULL.
    type Scene: PartialEq;

    /// `item->is_group`.
    fn is_group(&mut self, item: Self::Item) -> bool;
    /// `scene->first_item`; `None` for NULL.
    fn first_item(&mut self) -> Option<Self::Item>;
    /// `item->next`; `None` for NULL.
    fn next(&mut self, item: Self::Item) -> Option<Self::Item>;
    /// `group->source->context.data`, read only for a group.
    fn sub_scene(&mut self, group: Self::Item) -> Self::Scene;
    /// `item->parent`.
    fn parent(&mut self, item: Self::Item) -> Self::Scene;
}

/// `get_sceneitem_parent_group(scene, group_subitem)`.
pub fn parent_group<T: ParentGroup>(t: &mut T, group_subitem: T::Item) -> Option<T::Item> {
    if t.is_group(group_subitem) {
        return None;
    }

    let mut item = t.first_item();
    while let Some(cur) = item {
        if t.is_group(cur) && t.sub_scene(cur) == t.parent(group_subitem) {
            return Some(cur);
        }
        item = t.next(cur);
    }

    None
}
