//! `detach_sceneitem()` and `attach_sceneitem()` of `obs-scenes-item-link.c.h`
//! (#7338): unlink a scene item from its parent scene's item list, and link
//! it into a scene's list after an item or at the bottom. The reorder, group
//! add/remove, ungroup, insert-group and remove paths run them under the
//! scene's lock.
//!
//! - [`detach`]: the item's previous item (or, with none, its parent scene's
//!   first item) takes the item's next; the next item, if any, takes the
//!   item's previous; the item's parent is cleared. Its own `prev` and `next`
//!   are left as they were.
//! - [`attach`]: the item takes `prev` and the scene, then goes after `prev`
//!   (taking `prev`'s old next) or, with no `prev`, at the bottom (taking the
//!   scene's old first item).
//!
//! Every field is read again where the original reads it, after the writes
//! before it, so a list in any shape (even an item after itself) ends the
//! same. C keeps the fields behind [`ItemLink`]. No intentional differences.

/// The list fields of items and scenes.
pub trait ItemLink {
    /// A scene.
    type Scene: Copy;
    /// A scene item.
    type Item: Copy;

    /// `item->prev`; `None` for NULL.
    fn prev(&mut self, item: Self::Item) -> Option<Self::Item>;
    /// `item->next`; `None` for NULL.
    fn next(&mut self, item: Self::Item) -> Option<Self::Item>;
    /// `item->parent` (a live scene where the original reads it).
    fn parent(&mut self, item: Self::Item) -> Self::Scene;
    /// `scene->first_item`; `None` for NULL.
    fn first_item(&mut self, scene: Self::Scene) -> Option<Self::Item>;
    /// `item->prev = prev`.
    fn set_prev(&mut self, item: Self::Item, prev: Option<Self::Item>);
    /// `item->next = next`.
    fn set_next(&mut self, item: Self::Item, next: Option<Self::Item>);
    /// `item->parent = parent`.
    fn set_parent(&mut self, item: Self::Item, parent: Option<Self::Scene>);
    /// `scene->first_item = item`.
    fn set_first_item(&mut self, scene: Self::Scene, item: Option<Self::Item>);
}

/// `detach_sceneitem(item)`.
pub fn detach<T: ItemLink>(_t: &mut T, _item: T::Item) {
    todo!("#7338: detach_sceneitem")
}

/// `attach_sceneitem(parent, item, prev)`; `None` is a NULL `prev`.
pub fn attach<T: ItemLink>(_t: &mut T, _parent: T::Scene, _item: T::Item, _prev: Option<T::Item>) {
    todo!("#7338: attach_sceneitem")
}
