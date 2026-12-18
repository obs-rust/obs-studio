//! `scene_load_item()` and `scene_load()` of `obs-scene-load.c.h`: the
//! scene and group source types' `.load`, and the item reader under it
//! (#7148).
//!
//! The scene reader removes the scene's items, takes "cx" and "cy" for a
//! custom size (and marks the size custom), "id_counter" only when it has a
//! user value, and whether coordinates are absolute from the core's private
//! data; then it reads each entry of "items" in order.
//!
//! The item reader skips a group's backup entry, looks the source up by
//! "source_uuid" when it is a full uuid and else (or when that finds
//! nothing) by "name", and warns and stops when there is none. It adds the
//! item with the saved "id" (warning, releasing the source and stopping when
//! that fails), signals "item_add", marks a group item, defaults "align" to
//! top left, reads "rot", "align", "visible" and "locked", and the transform:
//! with relative coordinates and every relative key saved,
//! "pos_rel"/"scale_rel"/"scale_ref"; otherwise "pos" (converted from pixels
//! with relative coordinates) and "scale" ([`item_names::transform_keys`]).
//! Then the private settings (an empty object when none was saved), the
//! visibility and lock through their setters, the bounds type (an unknown
//! one is none), alignment and crop flag, the bounds (relative,
//! absolute or converted, [`item_names::bounds_keys`]), the crop through the
//! clamping setter, the scale filter, blend method and blend type by name,
//! the show and hide transitions when saved, and last the source's release
//! and the transform update.
//!
//! The safe core decides the order and the keys; C keeps the items' and
//! scenes' fields, the atomics, the locks, the lookups, the coordinate
//! conversions, the signal, the warnings and every `obs_data_*` call behind
//! [`Load`]. No intentional differences.

use core::ffi::CStr;

/// `UUID_STR_LENGTH`: the length of a full uuid string.
pub const UUID_STR_LENGTH: usize = 36;

/// `OBS_ALIGN_TOP | OBS_ALIGN_LEFT`, the "align" default.
pub const ALIGN_TOP_LEFT: i64 = 4 | 1;

/// An item's `struct vec2` field that `obs_data_get_vec2()` reads into.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    /// `item->pos`.
    Pos,
    /// `item->scale`.
    Scale,
    /// `item->scale_ref`.
    ScaleRef,
    /// `item->bounds`.
    Bounds,
}

/// `obs_scene_crop_from_int64()`: a saved crop clamped to the `int` range.
#[must_use]
pub fn crop_from_int64(crop: i64) -> i32 {
    i32::try_from(crop).unwrap_or(if crop > 0 { i32::MAX } else { i32::MIN })
}

/// The fields and calls of the load.
pub trait Load {
    /// A scene.
    type Scene: Copy;
    /// A scene item.
    type Item: Copy;
    /// A source reference from a lookup.
    type Source: Copy;
    /// An `obs_data_t`.
    type Data: Copy;
    /// An `obs_data_array_t`.
    type Array: Copy;
    /// A C string as `obs_data_get_string()` returned it.
    type Str: Copy;

    /// The bytes of a string, `None` for NULL.
    fn text(&self, s: Self::Str) -> Option<&CStr>;
    /// `astrcmpi(name, known) == 0`: the compare the name lookups take,
    /// libobs's own.
    fn name_equal(&self, name: &CStr, known: &CStr) -> bool;

    /// `obs_data_get_string(data, key)`.
    fn get_string(&mut self, data: Self::Data, key: &'static CStr) -> Self::Str;
    /// `obs_data_get_bool(data, key)`.
    fn get_bool(&mut self, data: Self::Data, key: &'static CStr) -> bool;
    /// `obs_data_get_int(data, key)`.
    fn get_int(&mut self, data: Self::Data, key: &'static CStr) -> i64;
    /// `obs_data_get_double(data, key)`.
    fn get_double(&mut self, data: Self::Data, key: &'static CStr) -> f64;
    /// `obs_data_get_vec2(data, key, &item->field)`: a missing key leaves
    /// the field as it is.
    fn get_vec2(&mut self, data: Self::Data, key: &'static CStr, item: Self::Item, field: Field);
    /// `obs_data_get_obj(data, key)`, `None` for NULL.
    fn get_obj(&mut self, data: Self::Data, key: &'static CStr) -> Option<Self::Data>;
    /// `obs_data_get_array(data, key)`, `None` for NULL.
    fn get_array(&mut self, data: Self::Data, key: &'static CStr) -> Option<Self::Array>;
    /// `obs_data_has_user_value(data, key)`.
    fn has_user_value(&mut self, data: Self::Data, key: &'static CStr) -> bool;
    /// `obs_data_set_default_int(data, key, value)`.
    fn set_default_int(&mut self, data: Self::Data, key: &'static CStr, value: i64);
    /// `obs_data_create()`.
    fn data_create(&mut self) -> Self::Data;
    /// `obs_data_release(data)`.
    fn data_release(&mut self, data: Self::Data);
    /// `obs_data_array_count(array)`.
    fn array_count(&mut self, array: Self::Array) -> usize;
    /// `obs_data_array_item(array, idx)`: a new reference.
    fn array_item(&mut self, array: Self::Array, idx: usize) -> Self::Data;
    /// `obs_data_array_release(array)`.
    fn array_release(&mut self, array: Self::Array);

    /// `remove_all_items(scene)`.
    fn remove_all_items(&mut self, scene: Self::Scene);
    /// `scene_store_size(scene, cx, cy)`.
    fn store_size(&mut self, scene: Self::Scene, cx: u32, cy: u32);
    /// `os_atomic_store_bool(&scene->custom_size, true)`.
    fn set_custom_size(&mut self, scene: Self::Scene);
    /// `scene->id_counter = value`.
    fn set_id_counter(&mut self, scene: Self::Scene, value: i64);
    /// `obs_data_get_bool(obs->data.private_data, "AbsoluteCoordinates")`.
    fn private_absolute_coordinates(&mut self) -> bool;
    /// `scene->absolute_coordinates = value`.
    fn set_scene_absolute(&mut self, scene: Self::Scene, value: bool);
    /// `obs_source_get_name(scene->source)`.
    fn scene_name(&mut self, scene: Self::Scene) -> Self::Str;
    /// The "item_add" signal on the scene's source, with "scene" and
    /// "item".
    fn signal_item_add(&mut self, scene: Self::Scene, item: Self::Item);

    /// `obs_get_source_by_uuid(uuid)`, `None` for NULL.
    fn source_by_uuid(&mut self, uuid: Self::Str) -> Option<Self::Source>;
    /// `obs_get_source_by_name(name)`, `None` for NULL.
    fn source_by_name(&mut self, name: Self::Str) -> Option<Self::Source>;
    /// `obs_source_release(source)`.
    fn source_release(&mut self, source: Self::Source);
    /// `strcmp(source->info.id, group_info.id) == 0`.
    fn source_is_group(&mut self, source: Self::Source) -> bool;
    /// The "Source %s not found!" warning.
    fn warn_not_found(&mut self, name: Self::Str);
    /// The "Could not add source '%s' to scene '%s'!" warning.
    fn warn_not_added(&mut self, name: Self::Str, scene_name: Self::Str);

    /// `obs_scene_add_internal(scene, source, NULL, id)`, `None` for NULL.
    fn add_internal(
        &mut self,
        scene: Self::Scene,
        source: Self::Source,
        id: i64,
    ) -> Option<Self::Item>;
    /// `item->is_group = value`.
    fn set_is_group(&mut self, item: Self::Item, value: bool);
    /// `item->rot = value`.
    fn set_rot(&mut self, item: Self::Item, value: f32);
    /// `item->align = value`.
    fn set_align(&mut self, item: Self::Item, value: u32);
    /// `item->absolute_coordinates`.
    fn absolute_coordinates(&mut self, item: Self::Item) -> bool;
    /// `pos_from_absolute(&item->pos, &item->pos, item)`.
    fn pos_from_absolute(&mut self, item: Self::Item);
    /// `size_from_absolute(&item->bounds, &item->bounds, item)`.
    fn bounds_from_absolute(&mut self, item: Self::Item);
    /// `obs_data_release(item->private_settings)`.
    fn release_private_settings(&mut self, item: Self::Item);
    /// `item->private_settings = data`.
    fn set_private_settings(&mut self, item: Self::Item, data: Self::Data);
    /// `obs_sceneitem_set_visibility(item, value)`.
    fn set_visibility(&mut self, item: Self::Item, value: bool);
    /// `obs_sceneitem_set_locked(item, value)`.
    fn set_locked(&mut self, item: Self::Item, value: bool);
    /// `item->bounds_type = value`.
    fn set_bounds_type(&mut self, item: Self::Item, value: u32);
    /// `item->bounds_align = value`.
    fn set_bounds_align(&mut self, item: Self::Item, value: u32);
    /// `item->crop_to_bounds = value`.
    fn set_crop_to_bounds(&mut self, item: Self::Item, value: bool);
    /// `obs_sceneitem_set_crop(item, &crop)`: left, top, right, bottom.
    fn set_crop(&mut self, item: Self::Item, crop: [i32; 4]);
    /// `item->scale_filter = value`.
    fn set_scale_filter(&mut self, item: Self::Item, value: i32);
    /// `item->blend_method = value`.
    fn set_blend_method(&mut self, item: Self::Item, value: i32);
    /// `item->blend_type = value`.
    fn set_blend_type(&mut self, item: Self::Item, value: i32);
    /// `obs_sceneitem_transition_load(item, data, show)`.
    fn transition_load(&mut self, item: Self::Item, data: Self::Data, show: bool);
    /// `update_item_transform(item, false)`.
    fn update_transform(&mut self, item: Self::Item);
}

/// `scene_load_item(scene, item_data)`.
pub fn load_item<T: Load>(_t: &mut T, _scene: T::Scene, _item_data: T::Data) {
    todo!("#7148")
}

/// `scene_load(scene, settings)`.
pub fn load_scene<T: Load>(_t: &mut T, _scene: T::Scene, _settings: T::Data) {
    todo!("#7148")
}
