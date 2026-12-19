//! `sceneitems_check2()` and `build_current_order_info()` of
//! `obs-scenes-reorder-check.c.h` (#7224): the check `obs_scene_reorder_items2()`
//! runs, through `obs_scene_reorder_items2_check()`, with the scene's full
//! lock held.
//!
//! The current order is built by walking the scene's items from
//! `first_item` along `next`. Each item gives the pair `(None, item)`. A
//! group item then gives, under its own scene's full lock, one pair
//! `(Some(group), sub_item)` for each item of that scene in list order, so a
//! group's items follow it directly. The check compares those pairs with the
//! asked-for order ([`crate::item_order::reorder_check`]).
//!
//! The safe core decides the walk and the order; C keeps the scenes' and
//! items' fields and the locks behind [`CurrentOrder`]. No intentional
//! differences.

use crate::item_order::Entry;

/// The fields and locks of the walk.
pub trait CurrentOrder {
    /// A scene (or a group's scene).
    type Scene: Copy;
    /// A scene item.
    type Item: Copy;

    /// `scene->first_item`, `None` for NULL.
    fn first_item(&mut self, scene: Self::Scene) -> Option<Self::Item>;
    /// `item->next`, `None` for NULL.
    fn next(&mut self, item: Self::Item) -> Option<Self::Item>;
    /// `item->is_group`.
    fn is_group(&mut self, item: Self::Item) -> bool;
    /// `item->source->context.data`, the group item's own scene.
    fn group_scene(&mut self, item: Self::Item) -> Self::Scene;
    /// `full_lock(scene)`.
    fn full_lock(&mut self, scene: Self::Scene);
    /// `full_unlock(scene)`.
    fn full_unlock(&mut self, scene: Self::Scene);
}

/// `build_current_order_info(scene, ...)`: the scene's (group, item) pairs.
pub fn current_order<T: CurrentOrder>(t: &mut T, scene: T::Scene) -> Vec<Entry<T::Item>> {
    let mut items = Vec::new();

    let mut item = t.first_item(scene);
    while let Some(current) = item {
        items.push(Entry {
            group: None,
            item: current,
        });

        if t.is_group(current) {
            let sub_scene = t.group_scene(current);

            t.full_lock(sub_scene);

            let mut sub_item = t.first_item(sub_scene);
            while let Some(sub) = sub_item {
                items.push(Entry {
                    group: Some(current),
                    item: sub,
                });
                sub_item = t.next(sub);
            }

            t.full_unlock(sub_scene);
        }

        item = t.next(current);
    }

    items
}
