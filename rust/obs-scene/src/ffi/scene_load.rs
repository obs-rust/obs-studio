//! `scene_load_item()` and `scene_load()` over the private adapter
//! `libobs/obs-scene-load-fields.c.h`, which keeps the items' and scenes'
//! fields, the atomics, the lookups, the coordinate conversions, the
//! signal, the warnings, `remove_all_items()`, `obs_scene_add_internal()`
//! and the `obs_data_*` calls in C. No layout is mirrored: the item, the
//! scene, the source and the data objects stay opaque.
use crate::scene_load::{self, Field, Load};
use core::ffi::{CStr, c_char, c_int, c_void};

unsafe extern "C" {
    fn obs_scene_load_name_equal(name: *const c_char, known: *const c_char) -> bool;
    fn obs_scene_load_get_string(data: *mut c_void, name: *const c_char) -> *const c_char;
    fn obs_scene_load_get_bool(data: *mut c_void, name: *const c_char) -> bool;
    fn obs_scene_load_get_int(data: *mut c_void, name: *const c_char) -> i64;
    fn obs_scene_load_get_double(data: *mut c_void, name: *const c_char) -> f64;
    fn obs_scene_load_get_vec2(
        data: *mut c_void,
        name: *const c_char,
        item: *mut c_void,
        field: c_int,
    );
    fn obs_scene_load_get_obj(data: *mut c_void, name: *const c_char) -> *mut c_void;
    fn obs_scene_load_get_array(data: *mut c_void, name: *const c_char) -> *mut c_void;
    fn obs_scene_load_has_user_value(data: *mut c_void, name: *const c_char) -> bool;
    fn obs_scene_load_set_default_int(data: *mut c_void, name: *const c_char, val: i64);
    fn obs_scene_load_data_create() -> *mut c_void;
    fn obs_scene_load_data_release(data: *mut c_void);
    fn obs_scene_load_array_count(array: *mut c_void) -> usize;
    fn obs_scene_load_array_item(array: *mut c_void, idx: usize) -> *mut c_void;
    fn obs_scene_load_array_release(array: *mut c_void);

    fn obs_scene_load_remove_all_items(scene: *mut c_void);
    fn obs_scene_load_store_size(scene: *mut c_void, cx: u32, cy: u32);
    fn obs_scene_load_set_custom_size(scene: *mut c_void);
    fn obs_scene_load_set_id_counter(scene: *mut c_void, value: i64);
    fn obs_scene_load_private_absolute() -> bool;
    fn obs_scene_load_set_scene_absolute(scene: *mut c_void, value: bool);
    fn obs_scene_load_scene_name(scene: *const c_void) -> *const c_char;
    fn obs_scene_load_signal_item_add(scene: *mut c_void, item: *mut c_void);

    fn obs_scene_load_source_by_uuid(uuid: *const c_char) -> *mut c_void;
    fn obs_scene_load_source_by_name(name: *const c_char) -> *mut c_void;
    fn obs_scene_load_source_release(source: *mut c_void);
    fn obs_scene_load_source_is_group(source: *const c_void) -> bool;
    fn obs_scene_load_warn_not_found(name: *const c_char);
    fn obs_scene_load_warn_not_added(name: *const c_char, scene_name: *const c_char);

    fn obs_scene_load_add_internal(
        scene: *mut c_void,
        source: *mut c_void,
        insert_after: *mut c_void,
        id: i64,
    ) -> *mut c_void;
    fn obs_scene_load_set_is_group(item: *mut c_void, value: bool);
    fn obs_scene_load_set_rot(item: *mut c_void, value: f32);
    fn obs_scene_load_set_align(item: *mut c_void, value: u32);
    fn obs_scene_load_item_absolute(item: *const c_void) -> bool;
    fn obs_scene_load_item_pos_from_absolute(item: *mut c_void);
    fn obs_scene_load_item_bounds_from_absolute(item: *mut c_void);
    fn obs_scene_load_release_private_settings(item: *mut c_void);
    fn obs_scene_load_set_private_settings(item: *mut c_void, data: *mut c_void);
    fn obs_scene_load_set_visibility(item: *mut c_void, value: bool);
    fn obs_scene_load_set_locked(item: *mut c_void, value: bool);
    fn obs_scene_load_set_bounds_type(item: *mut c_void, value: u32);
    fn obs_scene_load_set_bounds_align(item: *mut c_void, value: u32);
    fn obs_scene_load_set_crop_to_bounds(item: *mut c_void, value: bool);
    fn obs_scene_load_set_crop(
        item: *mut c_void,
        left: c_int,
        top: c_int,
        right: c_int,
        bottom: c_int,
    );
    fn obs_scene_load_set_scale_filter(item: *mut c_void, value: c_int);
    fn obs_scene_load_set_blend_method(item: *mut c_void, value: c_int);
    fn obs_scene_load_set_blend_type(item: *mut c_void, value: c_int);
    fn obs_scene_load_transition(item: *mut c_void, data: *mut c_void, show: bool);
    fn obs_scene_load_update_transform(item: *mut c_void);
    fn obs_scene_load_item_release(item: *mut c_void);
}

/// A scene item the adapter added.
#[derive(Clone, Copy)]
struct Item(*mut c_void);

/// The scene the caller passed.
#[derive(Clone, Copy)]
struct Scene(*mut c_void);

/// A source reference from a lookup.
#[derive(Clone, Copy)]
struct Source(*mut c_void);

/// An `obs_data_t` passed on as the adapter or the caller gave it.
#[derive(Clone, Copy)]
struct Data(*mut c_void);

/// An `obs_data_array_t` the adapter returned.
#[derive(Clone, Copy)]
struct Array(*mut c_void);

/// A C string passed on unchanged (NULL included).
#[derive(Clone, Copy)]
struct Str(*const c_char);

fn non_null(ptr: *mut c_void) -> Option<*mut c_void> {
    (!ptr.is_null()).then_some(ptr)
}

fn field(field: Field) -> c_int {
    match field {
        Field::Pos => 0,
        Field::Scale => 1,
        Field::ScaleRef => 2,
        Field::Bounds => 3,
    }
}

/// The adapter.
struct Live;

// SAFETY (every call below): the scene and the settings are the live ones
// the caller passed; every item, source, object and array is one the
// adapter just returned from them, passed on unchanged and in the
// original's order, and each reference is given back once, as in the
// original; the keys are static C strings, and every string is one the
// adapter returned from an object still held.
impl Load for Live {
    type Scene = Scene;
    type Item = Item;
    type Source = Source;
    type Data = Data;
    type Array = Array;
    type Str = Str;

    fn text(&self, s: Str) -> Option<&CStr> {
        // SAFETY: `s` is NULL or a string `obs_data_get_string()` returned
        // from an object the load still holds.
        (!s.0.is_null()).then(|| unsafe { CStr::from_ptr(s.0) })
    }

    fn name_equal(&self, name: &CStr, known: &CStr) -> bool {
        // SAFETY: both are valid C strings.
        unsafe { obs_scene_load_name_equal(name.as_ptr(), known.as_ptr()) }
    }

    fn get_string(&mut self, data: Data, key: &'static CStr) -> Str {
        // SAFETY: see the impl.
        Str(unsafe { obs_scene_load_get_string(data.0, key.as_ptr()) })
    }

    fn get_bool(&mut self, data: Data, key: &'static CStr) -> bool {
        // SAFETY: see the impl.
        unsafe { obs_scene_load_get_bool(data.0, key.as_ptr()) }
    }

    fn get_int(&mut self, data: Data, key: &'static CStr) -> i64 {
        // SAFETY: see the impl.
        unsafe { obs_scene_load_get_int(data.0, key.as_ptr()) }
    }

    fn get_double(&mut self, data: Data, key: &'static CStr) -> f64 {
        // SAFETY: see the impl.
        unsafe { obs_scene_load_get_double(data.0, key.as_ptr()) }
    }

    fn get_vec2(&mut self, data: Data, key: &'static CStr, item: Item, f: Field) {
        // SAFETY: see the impl.
        unsafe { obs_scene_load_get_vec2(data.0, key.as_ptr(), item.0, field(f)) }
    }

    fn get_obj(&mut self, data: Data, key: &'static CStr) -> Option<Data> {
        // SAFETY: see the impl.
        non_null(unsafe { obs_scene_load_get_obj(data.0, key.as_ptr()) }).map(Data)
    }

    fn get_array(&mut self, data: Data, key: &'static CStr) -> Option<Array> {
        // SAFETY: see the impl.
        non_null(unsafe { obs_scene_load_get_array(data.0, key.as_ptr()) }).map(Array)
    }

    fn has_user_value(&mut self, data: Data, key: &'static CStr) -> bool {
        // SAFETY: see the impl.
        unsafe { obs_scene_load_has_user_value(data.0, key.as_ptr()) }
    }

    fn set_default_int(&mut self, data: Data, key: &'static CStr, value: i64) {
        // SAFETY: see the impl.
        unsafe { obs_scene_load_set_default_int(data.0, key.as_ptr(), value) }
    }

    fn data_create(&mut self) -> Data {
        // SAFETY: see the impl.
        Data(unsafe { obs_scene_load_data_create() })
    }

    fn data_release(&mut self, data: Data) {
        // SAFETY: see the impl.
        unsafe { obs_scene_load_data_release(data.0) }
    }

    fn array_count(&mut self, array: Array) -> usize {
        // SAFETY: see the impl.
        unsafe { obs_scene_load_array_count(array.0) }
    }

    fn array_item(&mut self, array: Array, idx: usize) -> Data {
        // SAFETY: see the impl; `idx` is below the count.
        Data(unsafe { obs_scene_load_array_item(array.0, idx) })
    }

    fn array_release(&mut self, array: Array) {
        // SAFETY: see the impl.
        unsafe { obs_scene_load_array_release(array.0) }
    }

    fn remove_all_items(&mut self, scene: Scene) {
        // SAFETY: see the impl.
        unsafe { obs_scene_load_remove_all_items(scene.0) }
    }

    fn store_size(&mut self, scene: Scene, cx: u32, cy: u32) {
        // SAFETY: see the impl.
        unsafe { obs_scene_load_store_size(scene.0, cx, cy) }
    }

    fn set_custom_size(&mut self, scene: Scene) {
        // SAFETY: see the impl.
        unsafe { obs_scene_load_set_custom_size(scene.0) }
    }

    fn set_id_counter(&mut self, scene: Scene, value: i64) {
        // SAFETY: see the impl.
        unsafe { obs_scene_load_set_id_counter(scene.0, value) }
    }

    fn private_absolute_coordinates(&mut self) -> bool {
        // SAFETY: the core is up while a scene loads.
        unsafe { obs_scene_load_private_absolute() }
    }

    fn set_scene_absolute(&mut self, scene: Scene, value: bool) {
        // SAFETY: see the impl.
        unsafe { obs_scene_load_set_scene_absolute(scene.0, value) }
    }

    fn scene_name(&mut self, scene: Scene) -> Str {
        // SAFETY: see the impl.
        Str(unsafe { obs_scene_load_scene_name(scene.0) })
    }

    fn signal_item_add(&mut self, scene: Scene, item: Item) {
        // SAFETY: see the impl.
        unsafe { obs_scene_load_signal_item_add(scene.0, item.0) }
    }

    fn source_by_uuid(&mut self, uuid: Str) -> Option<Source> {
        // SAFETY: see the impl.
        non_null(unsafe { obs_scene_load_source_by_uuid(uuid.0) }).map(Source)
    }

    fn source_by_name(&mut self, name: Str) -> Option<Source> {
        // SAFETY: see the impl.
        non_null(unsafe { obs_scene_load_source_by_name(name.0) }).map(Source)
    }

    fn source_release(&mut self, source: Source) {
        // SAFETY: see the impl.
        unsafe { obs_scene_load_source_release(source.0) }
    }

    fn source_is_group(&mut self, source: Source) -> bool {
        // SAFETY: see the impl.
        unsafe { obs_scene_load_source_is_group(source.0) }
    }

    fn warn_not_found(&mut self, name: Str) {
        // SAFETY: see the impl.
        unsafe { obs_scene_load_warn_not_found(name.0) }
    }

    fn warn_not_added(&mut self, name: Str, scene_name: Str) {
        // SAFETY: see the impl.
        unsafe { obs_scene_load_warn_not_added(name.0, scene_name.0) }
    }

    fn add_internal(&mut self, scene: Scene, source: Source, id: i64) -> Option<Item> {
        // SAFETY: see the impl.
        non_null(unsafe {
            obs_scene_load_add_internal(scene.0, source.0, core::ptr::null_mut(), id)
        })
        .map(Item)
    }

    fn set_is_group(&mut self, item: Item, value: bool) {
        // SAFETY: see the impl.
        unsafe { obs_scene_load_set_is_group(item.0, value) }
    }

    fn set_rot(&mut self, item: Item, value: f32) {
        // SAFETY: see the impl.
        unsafe { obs_scene_load_set_rot(item.0, value) }
    }

    fn set_align(&mut self, item: Item, value: u32) {
        // SAFETY: see the impl.
        unsafe { obs_scene_load_set_align(item.0, value) }
    }

    fn absolute_coordinates(&mut self, item: Item) -> bool {
        // SAFETY: see the impl.
        unsafe { obs_scene_load_item_absolute(item.0) }
    }

    fn pos_from_absolute(&mut self, item: Item) {
        // SAFETY: see the impl.
        unsafe { obs_scene_load_item_pos_from_absolute(item.0) }
    }

    fn bounds_from_absolute(&mut self, item: Item) {
        // SAFETY: see the impl.
        unsafe { obs_scene_load_item_bounds_from_absolute(item.0) }
    }

    fn release_private_settings(&mut self, item: Item) {
        // SAFETY: see the impl.
        unsafe { obs_scene_load_release_private_settings(item.0) }
    }

    fn set_private_settings(&mut self, item: Item, data: Data) {
        // SAFETY: see the impl; the item takes the reference.
        unsafe { obs_scene_load_set_private_settings(item.0, data.0) }
    }

    fn set_visibility(&mut self, item: Item, value: bool) {
        // SAFETY: see the impl.
        unsafe { obs_scene_load_set_visibility(item.0, value) }
    }

    fn set_locked(&mut self, item: Item, value: bool) {
        // SAFETY: see the impl.
        unsafe { obs_scene_load_set_locked(item.0, value) }
    }

    fn set_bounds_type(&mut self, item: Item, value: u32) {
        // SAFETY: see the impl.
        unsafe { obs_scene_load_set_bounds_type(item.0, value) }
    }

    fn set_bounds_align(&mut self, item: Item, value: u32) {
        // SAFETY: see the impl.
        unsafe { obs_scene_load_set_bounds_align(item.0, value) }
    }

    fn set_crop_to_bounds(&mut self, item: Item, value: bool) {
        // SAFETY: see the impl.
        unsafe { obs_scene_load_set_crop_to_bounds(item.0, value) }
    }

    fn set_crop(&mut self, item: Item, crop: [i32; 4]) {
        let [left, top, right, bottom] = crop;
        // SAFETY: see the impl.
        unsafe { obs_scene_load_set_crop(item.0, left, top, right, bottom) }
    }

    fn set_scale_filter(&mut self, item: Item, value: i32) {
        // SAFETY: see the impl.
        unsafe { obs_scene_load_set_scale_filter(item.0, value) }
    }

    fn set_blend_method(&mut self, item: Item, value: i32) {
        // SAFETY: see the impl.
        unsafe { obs_scene_load_set_blend_method(item.0, value) }
    }

    fn set_blend_type(&mut self, item: Item, value: i32) {
        // SAFETY: see the impl.
        unsafe { obs_scene_load_set_blend_type(item.0, value) }
    }

    fn transition_load(&mut self, item: Item, data: Data, show: bool) {
        // SAFETY: see the impl.
        unsafe { obs_scene_load_transition(item.0, data.0, show) }
    }

    fn update_transform(&mut self, item: Item) {
        // SAFETY: see the impl.
        unsafe { obs_scene_load_update_transform(item.0) }
    }

    fn item_release(&mut self, item: Item) {
        // SAFETY: the reference the add gave; the core does not touch the
        // item after it.
        unsafe { obs_scene_load_item_release(item.0) }
    }
}

/// `scene_load(data, settings)`: hidden (`rust-hidden.d`); the static
/// `scene_load()` of `obs-scene-load-fields.c.h`, the scene and group
/// source types' `.load`, calls it.
///
/// # Safety
/// As the original: `data` is a live scene and `settings` a live object.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_scene_load(data: *mut c_void, settings: *mut c_void) {
    scene_load::load_scene(&mut Live, Scene(data), Data(settings));
}

/// `scene_load_item(scene, item_data)`: hidden (`rust-hidden.d`); the
/// static `scene_load_item()` of `obs-scene-load-fields.c.h`, which
/// `obs_sceneitems_add()` reaches, calls it.
///
/// # Safety
/// As the original: `scene` is a live scene and `item_data` a live object.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_scene_load_item(scene: *mut c_void, item_data: *mut c_void) {
    scene_load::load_item(&mut Live, Scene(scene), Data(item_data));
}
