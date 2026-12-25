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
//! [`Load`].
//!
//! Intentional difference (#7740): the new item comes with a reference, which
//! is released last, so another thread that removes the item meanwhile does
//! not free it under the reader.

use core::ffi::CStr;

use crate::item_bounds_setters::valid_bounds_type;
use crate::item_names::{self, Keys};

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
    /// The item comes with a reference.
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
    /// `obs_sceneitem_release(item)`: the reference the add gave.
    fn item_release(&mut self, item: Self::Item);
}

/// `scene_load_item(scene, item_data)`.
pub fn load_item<T: Load>(t: &mut T, scene: T::Scene, item_data: T::Data) {
    let name = t.get_string(item_data, c"name");
    let src_uuid = t.get_string(item_data, c"source_uuid");

    if t.get_bool(item_data, c"group_item_backup") {
        return;
    }

    let mut source = None;
    if t.text(src_uuid)
        .is_some_and(|uuid| uuid.count_bytes() == UUID_STR_LENGTH)
    {
        source = t.source_by_uuid(src_uuid);
    }

    // Fall back to name if UUID was not found or is not set.
    if source.is_none() {
        source = t.source_by_name(name);
    }

    let Some(source) = source else {
        t.warn_not_found(name);
        return;
    };

    let id = t.get_int(item_data, c"id");
    let Some(item) = t.add_internal(scene, source, id) else {
        let scene_name = t.scene_name(scene);
        t.warn_not_added(name, scene_name);
        t.source_release(source);
        return;
    };

    t.signal_item_add(scene, item);

    let is_group = t.source_is_group(source);
    t.set_is_group(item, is_group);

    t.set_default_int(item_data, c"align", ALIGN_TOP_LEFT);

    // The C stores the double as a float and the int64 as a uint32_t.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    {
        let rot = t.get_double(item_data, c"rot") as f32;
        t.set_rot(item, rot);
        let align = t.get_int(item_data, c"align") as u32;
        t.set_align(item, align);
    }
    let visible = t.get_bool(item_data, c"visible");
    let lock = t.get_bool(item_data, c"locked");

    read_transform(t, item_data, item);

    t.release_private_settings(item);
    let private_settings = match t.get_obj(item_data, c"private_settings") {
        Some(data) => data,
        None => t.data_create(),
    };
    t.set_private_settings(item, private_settings);

    t.set_visibility(item, visible);
    t.set_locked(item, lock);

    read_bounds(t, item_data, item);
    read_crop(t, item_data, item);
    read_names(t, item_data, item);

    if let Some(show_data) = t.get_obj(item_data, c"show_transition") {
        t.transition_load(item, show_data, true);
        t.data_release(show_data);
    }

    if let Some(hide_data) = t.get_obj(item_data, c"hide_transition") {
        t.transition_load(item, hide_data, false);
        t.data_release(hide_data);
    }

    t.source_release(source);

    t.update_transform(item);

    t.item_release(item);
}

/// "pos", "scale" and "scale_ref", relative or in pixels.
fn read_transform<T: Load>(t: &mut T, item_data: T::Data, item: T::Item) {
    // Asked in this order, then passed to the choice; each is a plain
    // lookup in item_data.
    let has_pos_rel = t.has_user_value(item_data, c"pos_rel");
    let has_scale_rel = t.has_user_value(item_data, c"scale_rel");
    let has_scale_ref = t.has_user_value(item_data, c"scale_ref");
    let absolute = t.absolute_coordinates(item);
    let keys = item_names::transform_keys(absolute, has_pos_rel, has_scale_rel, has_scale_ref);

    if keys == Keys::Relative {
        t.get_vec2(item_data, c"pos_rel", item, Field::Pos);
        t.get_vec2(item_data, c"scale_rel", item, Field::Scale);
        t.get_vec2(item_data, c"scale_ref", item, Field::ScaleRef);
    } else {
        t.get_vec2(item_data, c"pos", item, Field::Pos);
        if keys == Keys::FromAbsolute {
            t.pos_from_absolute(item);
        }
        t.get_vec2(item_data, c"scale", item, Field::Scale);
    }
}

/// "bounds_type", "bounds_align", "bounds_crop" and the bounds.
fn read_bounds<T: Load>(t: &mut T, item_data: T::Data, item: T::Item) {
    let bounds_type = t.get_int(item_data, c"bounds_type");
    t.set_bounds_type(item, valid_bounds_type(bounds_type));
    // The C stores the int64 as a uint32_t.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let bounds_align = t.get_int(item_data, c"bounds_align") as u32;
    t.set_bounds_align(item, bounds_align);
    let crop_to_bounds = t.get_bool(item_data, c"bounds_crop");
    t.set_crop_to_bounds(item, crop_to_bounds);
    t.get_vec2(item_data, c"bounds", item, Field::Bounds);

    let has_bounds_rel = t.has_user_value(item_data, c"bounds_rel");
    let absolute = t.absolute_coordinates(item);
    let keys = item_names::bounds_keys(absolute, has_bounds_rel);

    if keys == Keys::Relative {
        t.get_vec2(item_data, c"bounds_rel", item, Field::Bounds);
    } else {
        t.get_vec2(item_data, c"bounds", item, Field::Bounds);
        if keys == Keys::FromAbsolute {
            t.bounds_from_absolute(item);
        }
    }
}

/// The crop, through the setter that clamps a negative crop to 0: a scene
/// collection OBS did not write can hold any value.
fn read_crop<T: Load>(t: &mut T, item_data: T::Data, item: T::Item) {
    let left = crop_from_int64(t.get_int(item_data, c"crop_left"));
    let top = crop_from_int64(t.get_int(item_data, c"crop_top"));
    let right = crop_from_int64(t.get_int(item_data, c"crop_right"));
    let bottom = crop_from_int64(t.get_int(item_data, c"crop_bottom"));
    t.set_crop(item, [left, top, right, bottom]);
}

/// The scale filter, blend method and blend type, by name.
fn read_names<T: Load>(t: &mut T, item_data: T::Data, item: T::Item) {
    let scale_filter_str = t.get_string(item_data, c"scale_filter");
    let scale_filter =
        item_names::scale_filter_from_name(t.text(scale_filter_str), |name, known| {
            t.name_equal(name, known)
        });
    t.set_scale_filter(item, scale_filter);

    let blend_method_str = t.get_string(item_data, c"blend_method");
    let blend_method =
        item_names::blend_method_from_name(t.text(blend_method_str), |name, known| {
            t.name_equal(name, known)
        });
    t.set_blend_method(item, blend_method);

    let blend_str = t.get_string(item_data, c"blend_type");
    let blend_type = item_names::blend_type_from_name(t.text(blend_str), |name, known| {
        t.name_equal(name, known)
    });
    t.set_blend_type(item, blend_type);
}

/// `scene_load(scene, settings)`.
pub fn load_scene<T: Load>(t: &mut T, scene: T::Scene, settings: T::Data) {
    let items = t.get_array(settings, c"items");

    t.remove_all_items(scene);

    if t.get_bool(settings, c"custom_size") {
        // The C casts each int64 to a uint32_t.
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let (cx, cy) = (
            t.get_int(settings, c"cx") as u32,
            t.get_int(settings, c"cy") as u32,
        );
        t.store_size(scene, cx, cy);
        t.set_custom_size(scene);
    }

    if t.has_user_value(settings, c"id_counter") {
        let id_counter = t.get_int(settings, c"id_counter");
        t.set_id_counter(scene, id_counter);
    }

    let absolute = t.private_absolute_coordinates();
    t.set_scene_absolute(scene, absolute);

    let Some(items) = items else {
        return;
    };

    let count = t.array_count(items);

    for i in 0..count {
        let item_data = t.array_item(items, i);
        load_item(t, scene, item_data);
        t.data_release(item_data);
    }

    t.array_release(items);
}
