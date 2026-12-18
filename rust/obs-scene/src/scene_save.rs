//! `scene_save_item()` and `scene_save()` of `obs-scene-save.c.h`: the
//! scene and group source types' `.save`, and the item writer under it that
//! `obs_sceneitem_save()` also reaches (#7117).
//!
//! The item writer creates the item's object and writes, in the original's
//! order, its source's name and uuid, its visibility (an atomic in C), lock,
//! rotation, scale reference, alignment, bounds type, alignment and crop
//! flag, its crop, id and whether it is a group's backup entry. An item
//! saved as a group's backup gets its position, scale and rotation taken out
//! of the group first (`get_ungrouped_transform()`). With relative
//! coordinates ([`crate::item_names::save_relative`]) it writes "pos", "scale" and
//! "bounds" converted to pixels for older versions (the scale from the
//! item's own scale, the bounds from its own bounds) and the relative values
//! as "pos_rel", "scale_rel" and "bounds_rel"; otherwise "pos", "scale" and
//! "bounds" as they are. A group then writes each item of its scene, in
//! order and under that scene's full lock, as its backup entries, before its
//! own. Then the scale filter, blend method and blend type names
//! ([`crate::item_names`]), the show and hide transition objects (released after
//! they are set) and the private settings; the object goes to the end of the
//! array and is released.
//!
//! The scene writer creates the array, takes the scene's full lock, writes
//! every item in order, then "id_counter", "custom_size" and, for a custom
//! size, "cx" and "cy"; after the unlock it sets "items" and releases the
//! array.
//!
//! The safe core decides the order and the keys; C keeps the items' and
//! scenes' fields, the atomics, the locks, the coordinate conversions, the
//! ungrouped transform, the transition objects and every `obs_data_*` call
//! behind [`Save`]. No intentional differences.

use core::ffi::CStr;

use obs_graphics::vec2::Vec2;

/// The fields and calls of the save.
pub trait Save {
    /// A scene item.
    type Item: Copy;
    /// A scene (or a group's scene).
    type Scene: Copy;
    /// An `obs_data_t`.
    type Data: Copy;
    /// An `obs_data_array_t`.
    type Array: Copy;
    /// A C string passed on unchanged (a source's name or uuid, or one of
    /// the names of [`crate::item_names`]).
    type Str: Copy + From<&'static CStr>;

    /// `obs_data_create()`.
    fn data_create(&mut self) -> Self::Data;
    /// `obs_data_release(data)`.
    fn data_release(&mut self, data: Self::Data);
    /// `obs_data_set_string(data, key, value)`.
    fn set_string(&mut self, data: Self::Data, key: &'static CStr, value: Self::Str);
    /// `obs_data_set_bool(data, key, value)`.
    fn set_bool(&mut self, data: Self::Data, key: &'static CStr, value: bool);
    /// `obs_data_set_double(data, key, value)`.
    fn set_double(&mut self, data: Self::Data, key: &'static CStr, value: f64);
    /// `obs_data_set_int(data, key, value)`.
    fn set_int(&mut self, data: Self::Data, key: &'static CStr, value: i64);
    /// `obs_data_set_vec2(data, key, &value)`.
    fn set_vec2(&mut self, data: Self::Data, key: &'static CStr, value: Vec2);
    /// `obs_data_set_obj(data, key, value)`.
    fn set_obj(&mut self, data: Self::Data, key: &'static CStr, value: Self::Data);
    /// `obs_data_set_array(data, key, value)`.
    fn set_array(&mut self, data: Self::Data, key: &'static CStr, value: Self::Array);
    /// `obs_data_array_create()`.
    fn array_create(&mut self) -> Self::Array;
    /// `obs_data_array_push_back(array, data)`.
    fn array_push_back(&mut self, array: Self::Array, data: Self::Data);
    /// `obs_data_array_release(array)`.
    fn array_release(&mut self, array: Self::Array);

    /// `obs_source_get_name(item->source)`.
    fn name(&mut self, item: Self::Item) -> Self::Str;
    /// `obs_source_get_uuid(item->source)`.
    fn uuid(&mut self, item: Self::Item) -> Self::Str;
    /// `item->pos`.
    fn pos(&mut self, item: Self::Item) -> Vec2;
    /// `item->scale`.
    fn scale(&mut self, item: Self::Item) -> Vec2;
    /// `item->rot`.
    fn rot(&mut self, item: Self::Item) -> f32;
    /// `get_ungrouped_transform(group, item, &pos, &scale, &rot)`: the
    /// three as they come back.
    fn ungrouped_transform(
        &mut self,
        group: Self::Item,
        item: Self::Item,
        pos: Vec2,
        scale: Vec2,
        rot: f32,
    ) -> (Vec2, Vec2, f32);
    /// `os_atomic_load_bool(&item->user_visible)`.
    fn visible(&mut self, item: Self::Item) -> bool;
    /// `item->locked`.
    fn locked(&mut self, item: Self::Item) -> bool;
    /// `item->scale_ref`.
    fn scale_ref(&mut self, item: Self::Item) -> Vec2;
    /// `(int)item->align`.
    fn align(&mut self, item: Self::Item) -> i32;
    /// `(int)item->bounds_type`.
    fn bounds_type(&mut self, item: Self::Item) -> i32;
    /// `(int)item->bounds_align`.
    fn bounds_align(&mut self, item: Self::Item) -> i32;
    /// `item->crop_to_bounds`.
    fn crop_to_bounds(&mut self, item: Self::Item) -> bool;
    /// `item->crop`: left, top, right, bottom.
    fn crop(&mut self, item: Self::Item) -> [i32; 4];
    /// `item->id`.
    fn id(&mut self, item: Self::Item) -> i64;
    /// `item->absolute_coordinates`.
    fn absolute_coordinates(&mut self, item: Self::Item) -> bool;
    /// `pos_to_absolute(&dst, &v, item)`.
    fn pos_to_absolute(&mut self, item: Self::Item, v: Vec2) -> Vec2;
    /// `item_canvas_scale(&dst, item)`: from the item's own scale.
    fn canvas_scale(&mut self, item: Self::Item) -> Vec2;
    /// `item->bounds`.
    fn bounds(&mut self, item: Self::Item) -> Vec2;
    /// `size_to_absolute(&dst, &v, item)`.
    fn size_to_absolute(&mut self, item: Self::Item, v: Vec2) -> Vec2;
    /// `item->is_group`.
    fn is_group(&mut self, item: Self::Item) -> bool;
    /// `item->source->context.data`: a group item's scene.
    fn group_scene(&mut self, group: Self::Item) -> Self::Scene;
    /// `(int)item->scale_filter`.
    fn scale_filter(&mut self, item: Self::Item) -> i32;
    /// `(int)item->blend_method`.
    fn blend_method(&mut self, item: Self::Item) -> i32;
    /// `(int)item->blend_type`.
    fn blend_type(&mut self, item: Self::Item) -> i32;
    /// `obs_sceneitem_transition_save(item, show)`: a new reference.
    fn transition_save(&mut self, item: Self::Item, show: bool) -> Self::Data;
    /// `item->private_settings`.
    fn private_settings(&mut self, item: Self::Item) -> Self::Data;

    /// `full_lock(scene)`.
    fn full_lock(&mut self, scene: Self::Scene);
    /// `full_unlock(scene)`.
    fn full_unlock(&mut self, scene: Self::Scene);
    /// `scene->first_item`, `None` for NULL.
    fn first_item(&mut self, scene: Self::Scene) -> Option<Self::Item>;
    /// `item->next`, `None` for NULL.
    fn next(&mut self, item: Self::Item) -> Option<Self::Item>;
    /// `scene->id_counter`.
    fn id_counter(&mut self, scene: Self::Scene) -> i64;
    /// `os_atomic_load_bool(&scene->custom_size)`.
    fn custom_size(&mut self, scene: Self::Scene) -> bool;
    /// `scene_load_cx(scene)`.
    fn cx(&mut self, scene: Self::Scene) -> u32;
    /// `scene_load_cy(scene)`.
    fn cy(&mut self, scene: Self::Scene) -> u32;
}

/// `scene_save_item(array, item, backup_group)`.
#[expect(
    clippy::todo,
    reason = "RED: the port lands in the next commit (#7117)"
)]
pub fn save_item<T: Save>(
    t: &mut T,
    array: T::Array,
    item: T::Item,
    backup_group: Option<T::Item>,
) {
    let _ = (t, array, item, backup_group);
    todo!("#7117")
}

/// `scene_save(scene, settings)`.
#[expect(
    clippy::todo,
    reason = "RED: the port lands in the next commit (#7117)"
)]
pub fn save_scene<T: Save>(t: &mut T, scene: T::Scene, settings: T::Data) {
    let _ = (t, scene, settings);
    todo!("#7117")
}
