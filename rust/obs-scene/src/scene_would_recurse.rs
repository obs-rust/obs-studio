//! `move_would_recurse()` and `contains_source_cb()` of
//! `obs-scenes-would-recurse.c.h` (#7231): whether moving an item into a
//! scene would make a scene contain itself, which `obs_scene_reorder_items2()`
//! and `obs_sceneitem_group_add_item()` ask before moving an item into a
//! group (obsproject/obs-studio#10466).
//!
//! The move recurses when the item's source is the scene's own source, or
//! when the scene's source shows up as a child anywhere in the item source's
//! full tree (`obs_source_enum_full_tree()`, which walks every child, hidden
//! ones included). Like the original, the walk is not cut short when the
//! scene is found.
//!
//! The safe core decides; C keeps the items' and scenes' `source` fields and
//! the tree walk behind [`WouldRecurse`]. No intentional differences.

/// The fields and the tree walk of the check.
pub trait WouldRecurse {
    /// A scene.
    type Scene: Copy;
    /// A scene item.
    type Item: Copy;
    /// A source (compared by identity).
    type Source: Copy + PartialEq;

    /// `item->source`.
    fn item_source(&mut self, item: Self::Item) -> Self::Source;
    /// `scene->source`.
    fn scene_source(&mut self, scene: Self::Scene) -> Self::Source;
    /// `obs_source_enum_full_tree(root, cb, param)`: `child` is called with
    /// every child of the tree in the walk's order.
    fn enum_full_tree(&mut self, root: Self::Source, child: &mut dyn FnMut(Self::Source));
}

/// `move_would_recurse(to, item)`.
pub fn would_recurse<T: WouldRecurse>(t: &mut T, to: T::Scene, item: T::Item) -> bool {
    let item_source = t.item_source(item);
    let target = t.scene_source(to);
    if item_source == target {
        return true;
    }

    // contains_source_cb(): a match sets the flag and the walk goes on.
    let mut found = false;
    t.enum_full_tree(item_source, &mut |child| {
        if child == target {
            found = true;
        }
    });
    found
}
