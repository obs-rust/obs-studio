//! `obs_scene_reorder_items` of `obs-scene-reorder-items.c.h`: relink a
//! scene's top-level items in the order of an array that holds each of them
//! once. Scripts and plugins call it through `obs.h`.
//!
//! The safe core decides the order of the original's steps; C keeps the
//! order array, the items' and scenes' fields (the list links included), the
//! scene's reference and lock and the signal behind [`ReorderItems`]. Each
//! step of the membership check is the order rule of #2899
//! (`obs_scene_item_order_match_item()`, [`crate::item_order::match_item`]).

/// The steps of `obs_scene_reorder_items()`, for a non-NULL scene and a
/// non-zero size.
pub trait ReorderItems {
    /// A scene item.
    type Item: Copy;
    /// A scene.
    type Scene: Copy;

    /// `obs_scene_get_ref(scene)`: a new strong reference, `None` when the
    /// scene is being destroyed.
    fn get_ref(&mut self, scene: Self::Scene) -> Option<Self::Scene>;
    /// `full_lock(scene)`: its video mutex, then its audio mutex.
    fn lock(&mut self, scene: Self::Scene);
    /// `scene->first_item`; `None` for NULL.
    fn first_item(&mut self, scene: Self::Scene) -> Option<Self::Item>;
    /// `item->next`; `None` for NULL.
    fn next(&mut self, item: Self::Item) -> Option<Self::Item>;
    /// `obs_scene_item_order_match_item(item_order, item_order_size, item,
    /// index, order_matches)`: whether the scene's item at `index` (from the
    /// bottom) is in the order; clears `order_matches` when its first entry
    /// is not at `index`.
    fn match_item(&mut self, item: Self::Item, index: usize, order_matches: &mut bool) -> bool;
    /// `item_order[index]`; `None` for NULL.
    fn entry(&mut self, index: usize) -> Option<Self::Item>;
    /// `scene->first_item = item` (NULL for `None`).
    fn set_first_item(&mut self, scene: Self::Scene, item: Option<Self::Item>);
    /// `item->prev = prev` (NULL for `None`).
    fn set_prev(&mut self, item: Self::Item, prev: Option<Self::Item>);
    /// `item->next = next` (NULL for `None`).
    fn set_next(&mut self, item: Self::Item, next: Option<Self::Item>);
    /// `full_unlock(scene)`: its audio mutex, then its video mutex.
    fn unlock(&mut self, scene: Self::Scene);
    /// `signal_reorder(scene->first_item)`: `"reorder"` on the first item's
    /// parent, the first item read after the unlock.
    fn signal_reorder(&mut self, scene: Self::Scene);
    /// `obs_scene_release(scene)`.
    fn release(&mut self, scene: Self::Scene);
}

/// `obs_scene_reorder_items(scene, item_order, item_order_size)`: `false`
/// for a NULL scene, a size of 0, a dying scene, an order that is not the
/// scene's items each once, or the order the scene already has; otherwise
/// the relinked scene, and `true`.
pub fn reorder_items<T: ReorderItems>(t: &mut T, scene: Option<T::Scene>, size: usize) -> bool {
    let Some(scene) = scene else {
        return false;
    };
    if size == 0 {
        return false;
    }
    let Some(scene) = t.get_ref(scene) else {
        return false;
    };

    t.lock(scene);

    let mut order_matches = true;
    if !sceneitems_match(t, scene, size, &mut order_matches) || order_matches {
        t.unlock(scene);
        t.release(scene);
        return false;
    }

    let first = t.entry(0);
    t.set_first_item(scene, first);

    // The check let through only the scene's own items, as many as the
    // size, so every entry is a distinct item of the scene (the C writes
    // through each unchecked).
    let mut prev = None;
    for index in 0..size {
        let Some(item) = t.entry(index) else {
            continue;
        };
        t.set_prev(item, prev);
        t.set_next(item, None);
        if let Some(prev) = prev {
            t.set_next(prev, Some(item));
        }
        prev = Some(item);
    }

    t.unlock(scene);

    t.signal_reorder(scene);
    t.release(scene);
    true
}

/// `sceneitems_match()`: whether every item of the scene, from the bottom,
/// is in the order and the order holds no more entries than the scene
/// items; clears `order_matches` when one is not at its own index.
fn sceneitems_match<T: ReorderItems>(
    t: &mut T,
    scene: T::Scene,
    size: usize,
    order_matches: &mut bool,
) -> bool {
    let mut item = t.first_item(scene);
    let mut count = 0;
    while let Some(current) = item {
        if !t.match_item(current, count, order_matches) {
            return false;
        }
        item = t.next(current);
        count += 1;
    }
    count == size
}
