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
pub fn detach<T: ItemLink>(t: &mut T, item: T::Item) {
    if t.prev(item).is_some() {
        // `item->prev->next = item->next`: the target first, then the value
        // (two reads with no write between, so their order does not matter).
        if let Some(prev) = t.prev(item) {
            let next = t.next(item);
            t.set_next(prev, next);
        }
    } else {
        let parent = t.parent(item);
        let next = t.next(item);
        t.set_first_item(parent, next);
    }

    if t.next(item).is_some() {
        // `item->next->prev = item->prev`.
        if let Some(next) = t.next(item) {
            let prev = t.prev(item);
            t.set_prev(next, prev);
        }
    }

    t.set_parent(item, None);
}

/// `attach_sceneitem(parent, item, prev)`; `None` is a NULL `prev`.
pub fn attach<T: ItemLink>(t: &mut T, parent: T::Scene, item: T::Item, prev: Option<T::Item>) {
    t.set_prev(item, prev);
    t.set_parent(item, Some(parent));

    if let Some(prev) = prev {
        let next = t.next(prev);
        t.set_next(item, next);
        if t.next(prev).is_some() {
            // `prev->next->prev = item`.
            if let Some(next) = t.next(prev) {
                t.set_prev(next, Some(item));
            }
        }
        t.set_next(prev, Some(item));
    } else {
        let first = t.first_item(parent);
        t.set_next(item, first);
        if t.first_item(parent).is_some() {
            // `parent->first_item->prev = item`.
            if let Some(first) = t.first_item(parent) {
                t.set_prev(first, Some(item));
            }
        }
        t.set_first_item(parent, Some(item));
    }
}
