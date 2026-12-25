//! `obs_scene_duplicate` of `obs-scene-duplicate.c.h`: copies a scene with
//! its fields, filters, private settings and items (Studio Mode, the
//! frontend's "Duplicate Scene", `obs_source_duplicate()` of a scene,
//! scripts and plugins).
//!
//! The safe core runs the original's steps in its order: the NULL check, the
//! snapshot of the item list under the scene's full lock (a reference on
//! every item), the new scene and its fields, filters and private settings,
//! then for each snapshot item its route (a group copy, recursing with the
//! same type; a child copy, `dup_child()`, sharing an earlier item's copy of
//! the same source; or a new reference), the add, the item data and the copy
//! kept until the end, then the snapshot releases, the resize of a group and
//! the releases of the kept copies. The duplicate decisions are
//! `obs-source::source_duplicate`'s. C keeps the lock, the item and scene
//! fields (the list links included), the canvas, the scene creation, the
//! filter and settings copies, the source lookups, copies, references and
//! releases, `obs_scene_add()`, `duplicate_item_data()` (ungroup shares it)
//! and `resize_scene()` behind [`Duplicate`], so no layout is mirrored.
//!
//! Intentional difference (#7853): a signal handler can remove a new item
//! while it is added or while its data is copied. The C copied to the freed
//! item. Here the item comes with a reference, released after the copy, and
//! nothing is copied to an item that is in no scene.

use obs_source::source_duplicate::{self as decide, ItemRoute, Reuse};

/// The steps of `obs_scene_duplicate()`.
pub trait Duplicate {
    /// A scene.
    type Scene: Copy;
    /// A scene item.
    type Item: Copy;
    /// A source, compared by address.
    type Source: Copy + PartialEq;
    /// A name as `obs_source_get_name()` gives it, passed on unchanged.
    type Name: Copy;

    /// `obs_ptr_valid(scene, "obs_scene_duplicate")` for a NULL scene: its
    /// `LOG_DEBUG` line.
    fn null_scene(&mut self);
    /// `full_lock(scene)`: the video, then the audio mutex.
    fn lock(&mut self, scene: Self::Scene);
    /// `full_unlock(scene)`.
    fn unlock(&mut self, scene: Self::Scene);
    /// `scene->first_item`.
    fn first(&mut self, scene: Self::Scene) -> Option<Self::Item>;
    /// `item->next`.
    fn next(&mut self, item: Self::Item) -> Option<Self::Item>;
    /// `obs_sceneitem_addref(item)`.
    fn item_addref(&mut self, item: Self::Item);
    /// `obs_sceneitem_release(item)`.
    fn item_release(&mut self, item: Self::Item);
    /// `obs_weak_canvas_get_canvas(scene->source->canvas)`, then
    /// `create_private_id()` or `create_id()` on it with the scene's source
    /// id and `name`, then `obs_canvas_release()` of the canvas: the new
    /// scene.
    fn create(&mut self, scene: Self::Scene, name: Self::Name, private: bool) -> Self::Scene;
    /// `is_group`, the stored size, `custom_size`, `absolute_coordinates`,
    /// `last_width` and `last_height` of `scene` into `new_scene`.
    fn copy_fields(&mut self, new_scene: Self::Scene, scene: Self::Scene);
    /// `obs_source_copy_filters(new_scene->source, scene->source)`.
    fn copy_filters(&mut self, new_scene: Self::Scene, scene: Self::Scene);
    /// `obs_data_apply()` of `scene`'s source's private settings onto
    /// `new_scene`'s.
    fn copy_private_settings(&mut self, new_scene: Self::Scene, scene: Self::Scene);
    /// `scene->is_group`.
    fn is_group(&mut self, scene: Self::Scene) -> bool;
    /// `item->is_group`.
    fn item_is_group(&mut self, item: Self::Item) -> bool;
    /// `item->source`.
    fn item_source(&mut self, item: Self::Item) -> Self::Source;
    /// `obs_group_from_source(source)`; `None` for NULL.
    fn group_scene(&mut self, source: Self::Source) -> Option<Self::Scene>;
    /// `obs_scene_get_source(scene)`; `None` for NULL.
    fn scene_source(&mut self, scene: Self::Scene) -> Option<Self::Source>;
    /// `obs_source_get_name(source)`.
    fn source_name(&mut self, source: Self::Source) -> Self::Name;
    /// `obs_source_get_ref(source)`; `None` for NULL.
    fn get_ref(&mut self, source: Self::Source) -> Option<Self::Source>;
    /// `obs_source_duplicate(source, name, private)`, `None` for a NULL
    /// name; the copy, or `None` for NULL.
    fn duplicate_source(
        &mut self,
        source: Self::Source,
        name: Option<Self::Name>,
        private: bool,
    ) -> Option<Self::Source>;
    /// `obs_scene_add(scene, source)`, with a reference for the caller; `None`
    /// for NULL.
    fn add(&mut self, scene: Self::Scene, source: Self::Source) -> Option<Self::Item>;
    /// `item->parent == scene`.
    fn in_scene(&mut self, item: Self::Item, scene: Self::Scene) -> bool;
    /// `duplicate_item_data(new_item, item, false, false)`.
    fn copy_item_data(&mut self, new_item: Self::Item, item: Self::Item);
    /// `obs_source_release(source)`, NULL (`None`) included.
    fn release_source(&mut self, source: Option<Self::Source>);
    /// `resize_scene(scene)`.
    fn resize(&mut self, scene: Self::Scene);
    /// `obs_scene_duplicate_reuse(earlier, source, earlier_copied)`.
    fn reuse(
        &mut self,
        earlier: Self::Source,
        source: Self::Source,
        earlier_copied: bool,
    ) -> Reuse {
        decide::reuse(earlier, source, earlier_copied)
    }
}

/// `get_child_at_idx(new_scene, index)`: the source of the new scene's item
/// at `index`, `None` past the last item.
fn child_at<T: Duplicate>(call: &mut T, scene: T::Scene, index: usize) -> Option<T::Source> {
    let mut item = call.first(scene);
    for _ in 0..index {
        item = call.next(item?);
    }
    item.map(|item| call.item_source(item))
}

/// `dup_child()`: the source for the snapshot item at `index`, a new
/// reference to an earlier item's copy of the same source, or a new copy.
fn dup_child<T: Duplicate>(
    call: &mut T,
    items: &[T::Item],
    copies: &[Option<T::Source>],
    index: usize,
    new_scene: T::Scene,
    private: bool,
) -> Option<T::Source> {
    let item = items.get(index).copied()?;
    let source = call.item_source(item);

    // A source used by several items of the old scene is used by their items
    // of the new scene the same way, which also saves loading it again.
    for (earlier_index, (&earlier, copy)) in items.iter().zip(copies).take(index).enumerate() {
        let earlier = call.item_source(earlier);
        match call.reuse(earlier, source, copy.is_some()) {
            Reuse::None => {}
            Reuse::AtIndex => {
                let child = child_at(call, new_scene, earlier_index)?;
                return call.get_ref(child);
            }
            Reuse::Copy => return call.get_ref((*copy)?),
        }
    }

    // A copy keeps the old source's name; libobs makes the taken name unique
    // for a public copy and keeps it exactly for a private one.
    let name = Some(call.source_name(source));
    call.duplicate_source(source, name, private)
}

/// `dup_group()`: a copy of the group item's scene with the same type, named
/// after the group, as its source.
fn dup_group<T: Duplicate>(call: &mut T, group: T::Source, dup_type: i32) -> Option<T::Source> {
    let group_scene = call.group_scene(group);
    let name = call.source_name(group);
    let new_group = duplicate(call, group_scene, name, dup_type)?;
    call.scene_source(new_group)
}

/// `obs_scene_duplicate(scene, name, type)`: the new scene, or `None` (NULL)
/// for a NULL scene. `dup_type` is the `enum obs_scene_duplicate_type`
/// value.
pub fn duplicate<T: Duplicate>(
    call: &mut T,
    scene: Option<T::Scene>,
    name: T::Name,
    dup_type: i32,
) -> Option<T::Scene> {
    let make_unique = decide::unique(dup_type);
    let make_private = decide::private(dup_type);

    let Some(scene) = scene else {
        call.null_scene();
        return None;
    };

    call.lock(scene);
    let mut items = Vec::new();
    let mut item = call.first(scene);
    while let Some(listed) = item {
        items.push(listed);
        call.item_addref(listed);
        item = call.next(listed);
    }
    call.unlock(scene);

    let new_scene = call.create(scene, name, make_private);
    call.copy_fields(new_scene, scene);
    call.copy_filters(new_scene, scene);
    call.copy_private_settings(new_scene, scene);

    // A group's items are copied only for a private copy (Studio Mode with
    // "Duplicate Sources"); a public copy of a group keeps its sources.
    let is_group = call.is_group(scene);
    let make_unique = decide::keeps_unique(make_unique, is_group, dup_type);

    // Each new source is held until the end, as a handler of the new scene's
    // signals can remove its item before a later item reuses it.
    let mut copies: Vec<Option<T::Source>> = Vec::with_capacity(items.len());
    for (index, &item) in items.iter().enumerate() {
        let item_is_group = call.item_is_group(item);
        let source = match decide::item_route(item_is_group, make_unique) {
            ItemRoute::Group => {
                let group = call.item_source(item);
                dup_group(call, group, dup_type)
            }
            ItemRoute::Child => dup_child(call, &items, &copies, index, new_scene, make_private),
            ItemRoute::Ref => {
                let source = call.item_source(item);
                call.get_ref(source)
            }
        };

        let mut copy = None;
        if let Some(source) = source {
            let Some(new_item) = call.add(new_scene, source) else {
                call.release_source(Some(source));
                copies.push(None);
                continue;
            };
            if call.in_scene(new_item, new_scene) {
                call.copy_item_data(new_item, item);
            }
            call.item_release(new_item);
            copy = call.get_ref(source);
            call.release_source(Some(source));
        }
        copies.push(copy);
    }

    for &item in &items {
        call.item_release(item);
    }

    let new_is_group = call.is_group(new_scene);
    if decide::resizes(new_is_group) {
        call.resize(new_scene);
    }

    for copy in copies {
        call.release_source(copy);
    }
    Some(new_scene)
}
