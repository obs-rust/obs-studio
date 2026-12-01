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

use obs_source::source_duplicate::{self as decide, Reuse};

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
    /// `obs_scene_add(scene, source)`; `None` for NULL.
    fn add(&mut self, scene: Self::Scene, source: Self::Source) -> Option<Self::Item>;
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

/// `obs_scene_duplicate(scene, name, type)`: the new scene, or `None` (NULL)
/// for a NULL scene. `dup_type` is the `enum obs_scene_duplicate_type`
/// value.
pub fn duplicate<T: Duplicate>(
    call: &mut T,
    scene: Option<T::Scene>,
    name: T::Name,
    dup_type: i32,
) -> Option<T::Scene> {
    let _ = (call, scene, name, dup_type);
    todo!("#6069 GREEN")
}
