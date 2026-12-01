//! `obs_scene_insert_group` of `obs-scene-insert-group.c.h`: create a group
//! in a scene, in the place of the last of the given items, and move the
//! items into it in the array's order, keeping where they are drawn. Every
//! group creation goes through it (`obs_scene_add_group()`,
//! `obs_scene_add_group2()`, `obs_scene_insert_group2()`, the frontend's
//! "Group Selected Items", scripts and plugins).
//!
//! The safe core decides the order of the original's steps; C keeps the
//! items' and scenes' fields (the list links included), the scenes' locks,
//! the group scene's creation, the item add, the detach, the group
//! transforms, the active-child move, the group resize, the signal and the
//! releases behind [`GroupInsert`].

/// The steps of `obs_scene_insert_group()`, for a non-NULL scene.
pub trait GroupInsert {
    /// A scene item, possibly NULL where the original passes one on
    /// unchecked (an array element, the item `obs_scene_add_internal()`
    /// returned).
    type Item: Copy;
    /// A scene.
    type Scene: Copy + PartialEq;
    /// The scene's canvas, possibly NULL.
    type Canvas: Copy;
    /// The group's name as the caller passed it, possibly NULL.
    type Name: Copy;

    /// `items[index]`, read again each time the original reads it.
    fn item_at(&self, index: usize) -> Self::Item;
    /// `item->parent`.
    fn parent(&self, item: Self::Item) -> Self::Scene;
    /// `item->is_group`.
    fn is_group(&self, item: Self::Item) -> bool;
    /// `obs_weak_canvas_get_canvas(scene->source->canvas)`: a strong
    /// reference to the scene's canvas.
    fn canvas(&self, scene: Self::Scene) -> Self::Canvas;
    /// `create_id(canvas, group_info.id, name)`: the group's new scene,
    /// holding the creation's reference.
    fn create_group_scene(&self, canvas: Self::Canvas, name: Self::Name) -> Self::Scene;
    /// `obs_canvas_release(canvas)`.
    fn canvas_release(&self, canvas: Self::Canvas);
    /// `obs_scene_add_internal(scene, group_scene->source, insert_after, 0)`:
    /// the group item, after `insert_after` (at the end for `None`).
    fn add_internal(
        &self,
        scene: Self::Scene,
        group_scene: Self::Scene,
        insert_after: Option<Self::Item>,
    ) -> Self::Item;
    /// `obs_scene_release(scene)`: the creation's reference to the group's
    /// scene.
    fn scene_release(&self, scene: Self::Scene);
    /// `full_lock(scene)`: its video mutex, then its audio mutex.
    fn lock(&self, scene: Self::Scene);
    /// `full_unlock(scene)`: its audio mutex, then its video mutex.
    fn unlock(&self, scene: Self::Scene);
    /// `scene->first_item = item`.
    fn set_first_item(&self, scene: Self::Scene, item: Self::Item);
    /// `remove_group_transform(group, item)`: the item's transform in the
    /// group's parent scene (nothing for an item with no parent).
    fn remove_group_transform(&self, group: Self::Item, item: Self::Item);
    /// `detach_sceneitem(item)`: unlinks it from its scene and clears its
    /// parent.
    fn detach(&self, item: Self::Item);
    /// `item->next = next` (NULL for `None`).
    fn set_next(&self, item: Self::Item, next: Option<Self::Item>);
    /// `item->prev = prev` (NULL for `None`).
    fn set_prev(&self, item: Self::Item, prev: Option<Self::Item>);
    /// `item->parent = scene`.
    fn set_parent(&self, item: Self::Item, scene: Self::Scene);
    /// `move_active_child(from, to, item)`: the source's active-child link
    /// follows the item when the scenes differ and the item is active.
    fn move_active_child(&self, from: Self::Scene, to: Self::Scene, item: Self::Item);
    /// `apply_group_transform(item, group)`: the item's transform in the
    /// group.
    fn apply_group_transform(&self, item: Self::Item, group: Self::Item);
    /// `resize_group(group, false)`.
    fn resize_group(&self, group: Self::Item);
    /// `"item_add"` on the scene's source with the scene and the item, in a
    /// fixed 128-byte calldata stack.
    fn signal_item_add(&self, scene: Self::Scene, item: Self::Item);
}

/// `obs_scene_insert_group(scene, name, items, count)`: `None` (NULL) for a
/// NULL scene, or when an item of the array, walked from last to first, is
/// not in `scene` or is a group; otherwise the group item. `has_items` is
/// `items != NULL`; as in C, the array is read without that check whenever
/// `count` is not 0.
pub fn insert_group<T: GroupInsert>(
    t: &T,
    scene: Option<T::Scene>,
    name: T::Name,
    has_items: bool,
    count: usize,
) -> Option<T::Item> {
    let scene = scene?;

    // An item of another scene (a group's included) or a group refuses the
    // call; the array is walked from its last item back.
    for index in (0..count).rev() {
        let item = t.item_at(index);
        if t.parent(item) != scene || t.is_group(item) {
            return None;
        }
    }

    let canvas = t.canvas(scene);
    let group_scene = t.create_group_scene(canvas, name);
    t.canvas_release(canvas);

    let last = count.checked_sub(1).filter(|_| has_items);
    let group = t.add_internal(scene, group_scene, last.map(|index| t.item_at(index)));

    let Some(last) = last else {
        t.scene_release(group_scene);
        return Some(group);
    };

    t.lock(scene);
    t.lock(group_scene);
    t.set_first_item(group_scene, t.item_at(0));

    for index in (0..count).rev() {
        t.remove_group_transform(group, t.item_at(index));
        t.detach(t.item_at(index));
    }
    for index in 0..count {
        match index.checked_add(1).filter(|&next| next <= last) {
            Some(next) => {
                t.set_next(t.item_at(index), Some(t.item_at(next)));
                t.set_prev(t.item_at(next), Some(t.item_at(index)));
            }
            None => t.set_next(t.item_at(index), None),
        }
        t.set_parent(t.item_at(index), group_scene);
        t.move_active_child(scene, group_scene, t.item_at(index));
        t.apply_group_transform(t.item_at(index), group);
    }
    t.set_prev(t.item_at(0), None);
    t.resize_group(group);
    t.unlock(group_scene);
    t.unlock(scene);

    t.signal_item_add(scene, group);

    t.scene_release(group_scene);
    Some(group)
}
