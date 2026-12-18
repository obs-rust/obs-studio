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
//! coordinates ([`item_names::save_relative`]) it writes "pos", "scale" and
//! "bounds" converted to pixels for older versions (the scale from the
//! item's own scale, the bounds from its own bounds) and the relative values
//! as "pos_rel", "scale_rel" and "bounds_rel"; otherwise "pos", "scale" and
//! "bounds" as they are. A group then writes each item of its scene, in
//! order and under that scene's full lock, as its backup entries, before its
//! own. Then the scale filter, blend method and blend type names
//! ([`item_names`]), the show and hide transition objects (released after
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

use crate::item_names;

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
    /// the names of [`item_names`]).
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

/// `scene_save_item(array, item, backup_group)`: `backup_group` is the
/// group whose scene holds `item` when it is saved as that group's backup.
pub fn save_item<T: Save>(
    t: &mut T,
    array: T::Array,
    item: T::Item,
    backup_group: Option<T::Item>,
) {
    let item_data = t.data_create();
    let name = t.name(item);
    let src_uuid = t.uuid(item);
    let mut pos = t.pos(item);
    let mut scale = t.scale(item);
    let mut rot = t.rot(item);

    if let Some(group) = backup_group {
        (pos, scale, rot) = t.ungrouped_transform(group, item, pos, scale, rot);
    }

    write_fields(
        t,
        item_data,
        item,
        name,
        src_uuid,
        rot,
        backup_group.is_some(),
    );
    write_transform(t, item_data, item, pos, scale);

    if t.is_group(item) {
        let group_scene = t.group_scene(item);

        // Save the group's items as part of the main scene, but ignored:
        // a scene collection loaded in a previous version ungroups them.
        t.full_lock(group_scene);

        let mut group_item = t.first_item(group_scene);
        while let Some(current) = group_item {
            save_item(t, array, current, Some(item));
            group_item = t.next(current);
        }

        t.full_unlock(group_scene);
    }

    let scale_filter = item_names::scale_filter_name(t.scale_filter(item));
    t.set_string(item_data, c"scale_filter", scale_filter.into());

    let blend_method = item_names::blend_method_name(t.blend_method(item));
    t.set_string(item_data, c"blend_method", blend_method.into());

    let blend_type = item_names::blend_type_name(t.blend_type(item));
    t.set_string(item_data, c"blend_type", blend_type.into());

    let show_data = t.transition_save(item, true);
    t.set_obj(item_data, c"show_transition", show_data);
    t.data_release(show_data);

    let hide_data = t.transition_save(item, false);
    t.set_obj(item_data, c"hide_transition", hide_data);
    t.data_release(hide_data);

    let private_settings = t.private_settings(item);
    t.set_obj(item_data, c"private_settings", private_settings);

    t.array_push_back(array, item_data);
    t.data_release(item_data);
}

/// The keys from "name" to "group_item_backup", in the original's order.
fn write_fields<T: Save>(
    t: &mut T,
    item_data: T::Data,
    item: T::Item,
    name: T::Str,
    src_uuid: T::Str,
    rot: f32,
    backup: bool,
) {
    t.set_string(item_data, c"name", name);
    t.set_string(item_data, c"source_uuid", src_uuid);
    let visible = t.visible(item);
    t.set_bool(item_data, c"visible", visible);
    let locked = t.locked(item);
    t.set_bool(item_data, c"locked", locked);
    t.set_double(item_data, c"rot", f64::from(rot));
    let scale_ref = t.scale_ref(item);
    t.set_vec2(item_data, c"scale_ref", scale_ref);
    let align = t.align(item);
    t.set_int(item_data, c"align", i64::from(align));
    let bounds_type = t.bounds_type(item);
    t.set_int(item_data, c"bounds_type", i64::from(bounds_type));
    let bounds_align = t.bounds_align(item);
    t.set_int(item_data, c"bounds_align", i64::from(bounds_align));
    let crop_to_bounds = t.crop_to_bounds(item);
    t.set_bool(item_data, c"bounds_crop", crop_to_bounds);
    let [left, top, right, bottom] = t.crop(item);
    t.set_int(item_data, c"crop_left", i64::from(left));
    t.set_int(item_data, c"crop_top", i64::from(top));
    t.set_int(item_data, c"crop_right", i64::from(right));
    t.set_int(item_data, c"crop_bottom", i64::from(bottom));
    let id = t.id(item);
    t.set_int(item_data, c"id", id);
    t.set_bool(item_data, c"group_item_backup", backup);
}

/// "pos", "scale" and "bounds", and with relative coordinates the pixel
/// values for older versions beside "pos_rel", "scale_rel" and
/// "bounds_rel".
fn write_transform<T: Save>(t: &mut T, item_data: T::Data, item: T::Item, pos: Vec2, scale: Vec2) {
    let absolute = t.absolute_coordinates(item);
    if item_names::save_relative(absolute) {
        // For backwards compatibility, also store absolute values.
        let tmp_abs = t.pos_to_absolute(item, pos);
        t.set_vec2(item_data, c"pos", tmp_abs);
        t.set_vec2(item_data, c"pos_rel", pos);

        let tmp_abs = t.canvas_scale(item);
        t.set_vec2(item_data, c"scale", tmp_abs);
        t.set_vec2(item_data, c"scale_rel", scale);

        let bounds = t.bounds(item);
        let tmp_abs = t.size_to_absolute(item, bounds);
        t.set_vec2(item_data, c"bounds", tmp_abs);
        t.set_vec2(item_data, c"bounds_rel", bounds);
    } else {
        t.set_vec2(item_data, c"pos", pos);
        t.set_vec2(item_data, c"scale", scale);
        let bounds = t.bounds(item);
        t.set_vec2(item_data, c"bounds", bounds);
    }
}

/// `scene_save(scene, settings)`.
pub fn save_scene<T: Save>(t: &mut T, scene: T::Scene, settings: T::Data) {
    let array = t.array_create();

    t.full_lock(scene);

    let mut item = t.first_item(scene);
    while let Some(current) = item {
        save_item(t, array, current, None);
        item = t.next(current);
    }

    let id_counter = t.id_counter(scene);
    t.set_int(settings, c"id_counter", id_counter);
    let custom_size = t.custom_size(scene);
    t.set_bool(settings, c"custom_size", custom_size);
    if custom_size {
        let cx = t.cx(scene);
        t.set_int(settings, c"cx", i64::from(cx));
        let cy = t.cy(scene);
        t.set_int(settings, c"cy", i64::from(cy));
    }

    t.full_unlock(scene);

    t.set_array(settings, c"items", array);
    t.array_release(array);
}
