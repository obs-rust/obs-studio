//! `scene_save_item()` and `scene_save()` over the private adapter
//! `libobs/obs-scene-save-fields.c.h`, which keeps the items' and scenes'
//! fields, the atomics, the locks, the coordinate conversions,
//! `get_ungrouped_transform()`, the transition objects and the `obs_data_*`
//! calls in C. No layout is mirrored: the item, the scene and the data
//! objects stay opaque, and only `struct vec2` (a public graphics type)
//! crosses by pointer.
use crate::scene_save::{self, Save};
use core::ffi::{CStr, c_char, c_int, c_void};
use obs_graphics::ffi::vec2::vec2;
use obs_graphics::vec2::Vec2;

unsafe extern "C" {
    fn obs_scene_save_data_create() -> *mut c_void;
    fn obs_scene_save_data_release(data: *mut c_void);
    fn obs_scene_save_set_string(data: *mut c_void, name: *const c_char, val: *const c_char);
    fn obs_scene_save_set_bool(data: *mut c_void, name: *const c_char, val: bool);
    fn obs_scene_save_set_double(data: *mut c_void, name: *const c_char, val: f64);
    fn obs_scene_save_set_int(data: *mut c_void, name: *const c_char, val: i64);
    fn obs_scene_save_set_vec2(data: *mut c_void, name: *const c_char, val: *const vec2);
    fn obs_scene_save_set_obj(data: *mut c_void, name: *const c_char, obj: *mut c_void);
    fn obs_scene_save_set_array(data: *mut c_void, name: *const c_char, array: *mut c_void);
    fn obs_scene_save_array_create() -> *mut c_void;
    fn obs_scene_save_array_push_back(array: *mut c_void, obj: *mut c_void);
    fn obs_scene_save_array_release(array: *mut c_void);

    fn obs_scene_save_item_name(item: *const c_void) -> *const c_char;
    fn obs_scene_save_item_uuid(item: *const c_void) -> *const c_char;
    fn obs_scene_save_item_pos(item: *const c_void, pos: *mut vec2);
    fn obs_scene_save_item_scale(item: *const c_void, scale: *mut vec2);
    fn obs_scene_save_item_rot(item: *const c_void) -> f32;
    fn obs_scene_save_ungrouped_transform(
        group: *mut c_void,
        item: *mut c_void,
        pos: *mut vec2,
        scale: *mut vec2,
        rot: *mut f32,
    );
    fn obs_scene_save_item_visible(item: *const c_void) -> bool;
    fn obs_scene_save_item_locked(item: *const c_void) -> bool;
    fn obs_scene_save_item_scale_ref(item: *const c_void, scale_ref: *mut vec2);
    fn obs_scene_save_item_align(item: *const c_void) -> c_int;
    fn obs_scene_save_item_bounds_type(item: *const c_void) -> c_int;
    fn obs_scene_save_item_bounds_align(item: *const c_void) -> c_int;
    fn obs_scene_save_item_crop_to_bounds(item: *const c_void) -> bool;
    fn obs_scene_save_item_crop(
        item: *const c_void,
        left: *mut c_int,
        top: *mut c_int,
        right: *mut c_int,
        bottom: *mut c_int,
    );
    fn obs_scene_save_item_id(item: *const c_void) -> i64;
    fn obs_scene_save_item_absolute(item: *const c_void) -> bool;
    fn obs_scene_save_pos_to_absolute(dst: *mut vec2, v: *const vec2, item: *const c_void);
    fn obs_scene_save_item_canvas_scale(dst: *mut vec2, item: *const c_void);
    fn obs_scene_save_item_bounds(item: *const c_void, bounds: *mut vec2);
    fn obs_scene_save_size_to_absolute(dst: *mut vec2, v: *const vec2, item: *const c_void);
    fn obs_scene_save_item_is_group(item: *const c_void) -> bool;
    fn obs_scene_save_group_scene(group: *const c_void) -> *mut c_void;
    fn obs_scene_save_item_scale_filter(item: *const c_void) -> c_int;
    fn obs_scene_save_item_blend_method(item: *const c_void) -> c_int;
    fn obs_scene_save_item_blend_type(item: *const c_void) -> c_int;
    fn obs_scene_save_transition(item: *mut c_void, show: bool) -> *mut c_void;
    fn obs_scene_save_item_private_settings(item: *const c_void) -> *mut c_void;

    fn obs_scene_save_full_lock(scene: *mut c_void);
    fn obs_scene_save_full_unlock(scene: *mut c_void);
    fn obs_scene_save_first(scene: *const c_void) -> *mut c_void;
    fn obs_scene_save_next(item: *const c_void) -> *mut c_void;
    fn obs_scene_save_id_counter(scene: *const c_void) -> i64;
    fn obs_scene_save_custom_size(scene: *const c_void) -> bool;
    fn obs_scene_save_cx(scene: *const c_void) -> u32;
    fn obs_scene_save_cy(scene: *const c_void) -> u32;
}

/// A scene item: the one the caller passed, or one of a scene's list.
#[derive(Clone, Copy)]
struct Item(*mut c_void);

fn listed(ptr: *mut c_void) -> Option<Item> {
    (!ptr.is_null()).then_some(Item(ptr))
}

/// A scene as the caller or the adapter gave it.
#[derive(Clone, Copy)]
struct Scene(*mut c_void);

/// An `obs_data_t` passed on as the adapter or the caller gave it.
#[derive(Clone, Copy)]
struct Data(*mut c_void);

/// An `obs_data_array_t` passed on as the adapter or the caller gave it.
#[derive(Clone, Copy)]
struct Array(*mut c_void);

/// A C string passed on unchanged (NULL included).
#[derive(Clone, Copy)]
struct Str(*const c_char);

impl From<&'static CStr> for Str {
    fn from(s: &'static CStr) -> Self {
        Self(s.as_ptr())
    }
}

/// The adapter.
struct Live;

// SAFETY (every call below): the scene, the item, the backup group, the
// array and the settings are the live ones the caller passed or the adapter
// just returned from them, passed on unchanged and in the original's order;
// every item reached from a scene's list is live while that scene is locked,
// as in the original; the keys are static C strings, and every vector is a
// local.
impl Save for Live {
    type Item = Item;
    type Scene = Scene;
    type Data = Data;
    type Array = Array;
    type Str = Str;

    fn data_create(&mut self) -> Data {
        // SAFETY: see the impl.
        Data(unsafe { obs_scene_save_data_create() })
    }

    fn data_release(&mut self, data: Data) {
        // SAFETY: see the impl.
        unsafe { obs_scene_save_data_release(data.0) }
    }

    fn set_string(&mut self, data: Data, key: &'static CStr, value: Str) {
        // SAFETY: see the impl; `value` is the adapter's string or a static
        // one.
        unsafe { obs_scene_save_set_string(data.0, key.as_ptr(), value.0) }
    }

    fn set_bool(&mut self, data: Data, key: &'static CStr, value: bool) {
        // SAFETY: see the impl.
        unsafe { obs_scene_save_set_bool(data.0, key.as_ptr(), value) }
    }

    fn set_double(&mut self, data: Data, key: &'static CStr, value: f64) {
        // SAFETY: see the impl.
        unsafe { obs_scene_save_set_double(data.0, key.as_ptr(), value) }
    }

    fn set_int(&mut self, data: Data, key: &'static CStr, value: i64) {
        // SAFETY: see the impl.
        unsafe { obs_scene_save_set_int(data.0, key.as_ptr(), value) }
    }

    fn set_vec2(&mut self, data: Data, key: &'static CStr, value: Vec2) {
        let value = vec2::from(value);
        // SAFETY: see the impl.
        unsafe { obs_scene_save_set_vec2(data.0, key.as_ptr(), &value) }
    }

    fn set_obj(&mut self, data: Data, key: &'static CStr, value: Data) {
        // SAFETY: see the impl.
        unsafe { obs_scene_save_set_obj(data.0, key.as_ptr(), value.0) }
    }

    fn set_array(&mut self, data: Data, key: &'static CStr, value: Array) {
        // SAFETY: see the impl.
        unsafe { obs_scene_save_set_array(data.0, key.as_ptr(), value.0) }
    }

    fn array_create(&mut self) -> Array {
        // SAFETY: see the impl.
        Array(unsafe { obs_scene_save_array_create() })
    }

    fn array_push_back(&mut self, array: Array, data: Data) {
        // SAFETY: see the impl.
        unsafe { obs_scene_save_array_push_back(array.0, data.0) }
    }

    fn array_release(&mut self, array: Array) {
        // SAFETY: see the impl.
        unsafe { obs_scene_save_array_release(array.0) }
    }

    fn name(&mut self, item: Item) -> Str {
        // SAFETY: see the impl.
        Str(unsafe { obs_scene_save_item_name(item.0) })
    }

    fn uuid(&mut self, item: Item) -> Str {
        // SAFETY: see the impl.
        Str(unsafe { obs_scene_save_item_uuid(item.0) })
    }

    fn pos(&mut self, item: Item) -> Vec2 {
        let mut pos = vec2::default();
        // SAFETY: see the impl.
        unsafe { obs_scene_save_item_pos(item.0, &mut pos) };
        pos.into()
    }

    fn scale(&mut self, item: Item) -> Vec2 {
        let mut scale = vec2::default();
        // SAFETY: see the impl.
        unsafe { obs_scene_save_item_scale(item.0, &mut scale) };
        scale.into()
    }

    fn rot(&mut self, item: Item) -> f32 {
        // SAFETY: see the impl.
        unsafe { obs_scene_save_item_rot(item.0) }
    }

    fn ungrouped_transform(
        &mut self,
        group: Item,
        item: Item,
        pos: Vec2,
        scale: Vec2,
        rot: f32,
    ) -> (Vec2, Vec2, f32) {
        let mut pos = vec2::from(pos);
        let mut scale = vec2::from(scale);
        let mut rot = rot;
        // SAFETY: see the impl; `group` is the group whose scene holds
        // `item`.
        unsafe {
            obs_scene_save_ungrouped_transform(group.0, item.0, &mut pos, &mut scale, &mut rot);
        }
        (pos.into(), scale.into(), rot)
    }

    fn visible(&mut self, item: Item) -> bool {
        // SAFETY: see the impl.
        unsafe { obs_scene_save_item_visible(item.0) }
    }

    fn locked(&mut self, item: Item) -> bool {
        // SAFETY: see the impl.
        unsafe { obs_scene_save_item_locked(item.0) }
    }

    fn scale_ref(&mut self, item: Item) -> Vec2 {
        let mut scale_ref = vec2::default();
        // SAFETY: see the impl.
        unsafe { obs_scene_save_item_scale_ref(item.0, &mut scale_ref) };
        scale_ref.into()
    }

    fn align(&mut self, item: Item) -> i32 {
        // SAFETY: see the impl.
        unsafe { obs_scene_save_item_align(item.0) }
    }

    fn bounds_type(&mut self, item: Item) -> i32 {
        // SAFETY: see the impl.
        unsafe { obs_scene_save_item_bounds_type(item.0) }
    }

    fn bounds_align(&mut self, item: Item) -> i32 {
        // SAFETY: see the impl.
        unsafe { obs_scene_save_item_bounds_align(item.0) }
    }

    fn crop_to_bounds(&mut self, item: Item) -> bool {
        // SAFETY: see the impl.
        unsafe { obs_scene_save_item_crop_to_bounds(item.0) }
    }

    fn crop(&mut self, item: Item) -> [i32; 4] {
        let (mut left, mut top, mut right, mut bottom) = (0, 0, 0, 0);
        // SAFETY: see the impl.
        unsafe { obs_scene_save_item_crop(item.0, &mut left, &mut top, &mut right, &mut bottom) };
        [left, top, right, bottom]
    }

    fn id(&mut self, item: Item) -> i64 {
        // SAFETY: see the impl.
        unsafe { obs_scene_save_item_id(item.0) }
    }

    fn absolute_coordinates(&mut self, item: Item) -> bool {
        // SAFETY: see the impl.
        unsafe { obs_scene_save_item_absolute(item.0) }
    }

    fn pos_to_absolute(&mut self, item: Item, v: Vec2) -> Vec2 {
        let v = vec2::from(v);
        let mut dst = vec2::default();
        // SAFETY: see the impl.
        unsafe { obs_scene_save_pos_to_absolute(&mut dst, &v, item.0) };
        dst.into()
    }

    fn canvas_scale(&mut self, item: Item) -> Vec2 {
        let mut dst = vec2::default();
        // SAFETY: see the impl.
        unsafe { obs_scene_save_item_canvas_scale(&mut dst, item.0) };
        dst.into()
    }

    fn bounds(&mut self, item: Item) -> Vec2 {
        let mut bounds = vec2::default();
        // SAFETY: see the impl.
        unsafe { obs_scene_save_item_bounds(item.0, &mut bounds) };
        bounds.into()
    }

    fn size_to_absolute(&mut self, item: Item, v: Vec2) -> Vec2 {
        let v = vec2::from(v);
        let mut dst = vec2::default();
        // SAFETY: see the impl.
        unsafe { obs_scene_save_size_to_absolute(&mut dst, &v, item.0) };
        dst.into()
    }

    fn is_group(&mut self, item: Item) -> bool {
        // SAFETY: see the impl.
        unsafe { obs_scene_save_item_is_group(item.0) }
    }

    fn group_scene(&mut self, group: Item) -> Scene {
        // SAFETY: see the impl; a group item's source is its scene's.
        Scene(unsafe { obs_scene_save_group_scene(group.0) })
    }

    fn scale_filter(&mut self, item: Item) -> i32 {
        // SAFETY: see the impl.
        unsafe { obs_scene_save_item_scale_filter(item.0) }
    }

    fn blend_method(&mut self, item: Item) -> i32 {
        // SAFETY: see the impl.
        unsafe { obs_scene_save_item_blend_method(item.0) }
    }

    fn blend_type(&mut self, item: Item) -> i32 {
        // SAFETY: see the impl.
        unsafe { obs_scene_save_item_blend_type(item.0) }
    }

    fn transition_save(&mut self, item: Item, show: bool) -> Data {
        // SAFETY: see the impl.
        Data(unsafe { obs_scene_save_transition(item.0, show) })
    }

    fn private_settings(&mut self, item: Item) -> Data {
        // SAFETY: see the impl.
        Data(unsafe { obs_scene_save_item_private_settings(item.0) })
    }

    fn full_lock(&mut self, scene: Scene) {
        // SAFETY: see the impl.
        unsafe { obs_scene_save_full_lock(scene.0) }
    }

    fn full_unlock(&mut self, scene: Scene) {
        // SAFETY: see the impl; the lock was taken by `full_lock`.
        unsafe { obs_scene_save_full_unlock(scene.0) }
    }

    fn first_item(&mut self, scene: Scene) -> Option<Item> {
        // SAFETY: see the impl.
        listed(unsafe { obs_scene_save_first(scene.0) })
    }

    fn next(&mut self, item: Item) -> Option<Item> {
        // SAFETY: see the impl.
        listed(unsafe { obs_scene_save_next(item.0) })
    }

    fn id_counter(&mut self, scene: Scene) -> i64 {
        // SAFETY: see the impl.
        unsafe { obs_scene_save_id_counter(scene.0) }
    }

    fn custom_size(&mut self, scene: Scene) -> bool {
        // SAFETY: see the impl.
        unsafe { obs_scene_save_custom_size(scene.0) }
    }

    fn cx(&mut self, scene: Scene) -> u32 {
        // SAFETY: see the impl.
        unsafe { obs_scene_save_cx(scene.0) }
    }

    fn cy(&mut self, scene: Scene) -> u32 {
        // SAFETY: see the impl.
        unsafe { obs_scene_save_cy(scene.0) }
    }
}

/// `scene_save(data, settings)`: hidden (`rust-hidden.d`); the static
/// `scene_save()` of `obs-scene-save-fields.c.h`, the scene and group source
/// types' `.save`, calls it.
///
/// # Safety
/// As the original: `data` is a live scene and `settings` a live object;
/// every item of the scene's list (and of its groups' scenes) is live while
/// the scene is locked.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_scene_save(data: *mut c_void, settings: *mut c_void) {
    scene_save::save_scene(&mut Live, Scene(data), Data(settings));
}

/// `scene_save_item(array, item, backup_group)`: hidden (`rust-hidden.d`);
/// the static `scene_save_item()` of `obs-scene-save-fields.c.h`, which
/// `obs_sceneitem_save()` reaches, calls it.
///
/// # Safety
/// As the original: `array` is a live array, `item` a live item (as for
/// `obs_sceneitem_save()`, its scene need not be locked) and `backup_group`
/// NULL or the live group whose scene holds `item`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_scene_save_item(
    array: *mut c_void,
    item: *mut c_void,
    backup_group: *mut c_void,
) {
    scene_save::save_item(&mut Live, Array(array), Item(item), listed(backup_group));
}
