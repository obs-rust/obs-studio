//! `obs_load_source()` and `obs_load_private_source()` (#6581) over the
//! private adapters of `libobs/obs-source-load-entry-fields.c.h`: the
//! source's layout, the data calls, the canvas lookups and the source
//! setters stay C. The order of every read and call is the safe core's
//! ([`crate::load_source`]).
//!
//! Both are `EXPORT` in `obs.h`, so the shims are exported
//! (`libobs/cmake/rust-exports.d`).
use core::ffi::{CStr, c_char, c_int, c_longlong, c_void};
use core::ptr::NonNull;

use crate::load_source::{Host, load_source};

/// `obs_source_t`, opaque here.
pub type Source = c_void;
/// `obs_data_t`, opaque here.
pub type Data = c_void;
/// `obs_data_array_t`, opaque here.
pub type Array = c_void;
/// `obs_canvas_t`, opaque here.
pub type Canvas = c_void;

unsafe extern "C" {
    fn obs_source_load_entry_get_array(data: *mut Data, name: *const c_char) -> *mut Array;
    fn obs_source_load_entry_get_string(data: *mut Data, name: *const c_char) -> *const c_char;
    fn obs_source_load_entry_get_obj(data: *mut Data, name: *const c_char) -> *mut Data;
    fn obs_source_load_entry_get_int(data: *mut Data, name: *const c_char) -> c_longlong;
    fn obs_source_load_entry_get_double(data: *mut Data, name: *const c_char) -> f64;
    fn obs_source_load_entry_get_bool(data: *mut Data, name: *const c_char) -> bool;
    fn obs_source_load_entry_set_default_double(data: *mut Data, name: *const c_char, value: f64);
    fn obs_source_load_entry_set_default_int(
        data: *mut Data,
        name: *const c_char,
        value: c_longlong,
    );
    fn obs_source_load_entry_set_default_bool(data: *mut Data, name: *const c_char, value: bool);
    fn obs_source_load_entry_set_bool(data: *mut Data, name: *const c_char, value: bool);
    fn obs_source_load_entry_type_is_scene(id: *const c_char) -> bool;
    fn obs_source_load_entry_type_is_group(id: *const c_char) -> bool;
    fn obs_source_load_entry_canvas_by_uuid(uuid: *const c_char) -> *mut Canvas;
    fn obs_source_load_entry_main_canvas_ref() -> *mut Canvas;
    fn obs_source_load_entry_create(
        canvas: *mut Canvas,
        id: *const c_char,
        name: *const c_char,
        uuid: *const c_char,
        settings: *mut Data,
        hotkeys: *mut Data,
        prev_ver: u32,
        is_private: bool,
    ) -> *mut Source;
    fn obs_source_load_entry_owns_info_id(source: *const Source) -> bool;
    fn obs_source_load_entry_set_unversioned_id(source: *mut Source, id: *const c_char);
    fn obs_source_load_entry_canvas_release(canvas: *mut Canvas);
    fn obs_source_load_entry_data_release(data: *mut Data);
    fn obs_source_load_entry_output_flags(source: *const Source) -> u32;
    fn obs_source_load_entry_set_volume(source: *mut Source, volume: f32);
    fn obs_source_load_entry_set_balance(source: *mut Source, balance: f32);
    fn obs_source_load_entry_set_sync_offset(source: *mut Source, offset: i64);
    fn obs_source_load_entry_set_audio_mixers(source: *mut Source, mixers: u32);
    fn obs_source_load_entry_default_flags(source: *const Source) -> u32;
    fn obs_source_load_entry_set_flags(source: *mut Source, flags: u32);
    fn obs_source_load_entry_set_enabled(source: *mut Source, enabled: bool);
    fn obs_source_load_entry_set_muted(source: *mut Source, muted: bool);
    fn obs_source_load_entry_enable_push_to_mute(source: *mut Source, enabled: bool);
    fn obs_source_load_entry_set_push_to_mute_delay(source: *mut Source, delay: u64);
    fn obs_source_load_entry_enable_push_to_talk(source: *mut Source, enabled: bool);
    fn obs_source_load_entry_set_push_to_talk_delay(source: *mut Source, delay: u64);
    fn obs_source_load_entry_set_deinterlace_mode(source: *mut Source, mode: c_int);
    fn obs_source_load_entry_set_deinterlace_field_order(source: *mut Source, order: c_int);
    fn obs_source_load_entry_set_monitoring_enabled(source: *mut Source, enabled: bool);
    fn obs_source_load_entry_private_settings(source: *const Source) -> *mut Data;
    fn obs_source_load_entry_set_private_settings(source: *mut Source, data: *mut Data);
    fn obs_source_load_entry_data_create() -> *mut Data;
    fn obs_source_load_entry_array_count(array: *mut Array) -> usize;
    fn obs_source_load_entry_array_item(array: *mut Array, index: usize) -> *mut Data;
    fn obs_source_load_entry_filter_add(source: *mut Source, filter: *mut Source);
    fn obs_source_load_entry_release(source: *mut Source);
    fn obs_source_load_entry_array_release(array: *mut Array);
}

/// A source handle as the C passes it (never dereferenced here).
#[derive(Clone, Copy)]
pub struct SourcePtr(*mut Source);
/// A data handle as the C passes it (may be NULL).
#[derive(Clone, Copy)]
pub struct DataPtr(*mut Data);
/// An array handle.
#[derive(Clone, Copy)]
pub struct ArrayPtr(NonNull<Array>);
/// A C string as the C passes it.
#[derive(Clone, Copy)]
pub struct StrPtr(*const c_char);

/// The adapters on a live core. Every call below has the original's
/// contract: the caller passes a live saved source's data, the strings the
/// data getters return stay live while that data is held, and every handle
/// passed back is one an adapter returned.
struct Adapters;

/// NULL for no canvas.
fn canvas_ptr(canvas: Option<NonNull<Canvas>>) -> *mut Canvas {
    canvas.map_or(core::ptr::null_mut(), NonNull::as_ptr)
}

impl Host for Adapters {
    type Source = SourcePtr;
    type Data = DataPtr;
    type Array = ArrayPtr;
    type Canvas = NonNull<Canvas>;
    type Str = StrPtr;

    fn get_array(&mut self, data: DataPtr, name: &'static CStr) -> Option<ArrayPtr> {
        // SAFETY: the caller's data and a NUL-terminated key.
        NonNull::new(unsafe { obs_source_load_entry_get_array(data.0, name.as_ptr()) })
            .map(ArrayPtr)
    }
    fn get_string(&mut self, data: DataPtr, name: &'static CStr) -> StrPtr {
        // SAFETY: as `get_array`.
        StrPtr(unsafe { obs_source_load_entry_get_string(data.0, name.as_ptr()) })
    }
    fn get_obj(&mut self, data: DataPtr, name: &'static CStr) -> DataPtr {
        // SAFETY: as `get_array`.
        DataPtr(unsafe { obs_source_load_entry_get_obj(data.0, name.as_ptr()) })
    }
    fn get_int(&mut self, data: DataPtr, name: &'static CStr) -> i64 {
        // SAFETY: as `get_array`.
        unsafe { obs_source_load_entry_get_int(data.0, name.as_ptr()) }
    }
    fn get_double(&mut self, data: DataPtr, name: &'static CStr) -> f64 {
        // SAFETY: as `get_array`.
        unsafe { obs_source_load_entry_get_double(data.0, name.as_ptr()) }
    }
    fn get_bool(&mut self, data: DataPtr, name: &'static CStr) -> bool {
        // SAFETY: as `get_array`.
        unsafe { obs_source_load_entry_get_bool(data.0, name.as_ptr()) }
    }
    fn set_default_double(&mut self, data: DataPtr, name: &'static CStr, value: f64) {
        // SAFETY: as `get_array`.
        unsafe { obs_source_load_entry_set_default_double(data.0, name.as_ptr(), value) }
    }
    fn set_default_int(&mut self, data: DataPtr, name: &'static CStr, value: i64) {
        // SAFETY: as `get_array`.
        unsafe { obs_source_load_entry_set_default_int(data.0, name.as_ptr(), value) }
    }
    fn set_default_bool(&mut self, data: DataPtr, name: &'static CStr, value: bool) {
        // SAFETY: as `get_array`.
        unsafe { obs_source_load_entry_set_default_bool(data.0, name.as_ptr(), value) }
    }
    fn set_bool(&mut self, data: DataPtr, name: &'static CStr, value: bool) {
        // SAFETY: as `get_array`.
        unsafe { obs_source_load_entry_set_bool(data.0, name.as_ptr(), value) }
    }
    fn is_empty(&mut self, text: StrPtr) -> bool {
        // SAFETY: a string a data getter returned, live while the data is
        // held; the original reads its first byte the same way (`!*v_id`).
        unsafe { *text.0 == 0 }
    }
    fn type_is_scene(&mut self, id: StrPtr) -> bool {
        // SAFETY: a getter's string, as `is_empty`.
        unsafe { obs_source_load_entry_type_is_scene(id.0) }
    }
    fn type_is_group(&mut self, id: StrPtr) -> bool {
        // SAFETY: as `type_is_scene`.
        unsafe { obs_source_load_entry_type_is_group(id.0) }
    }
    fn canvas_by_uuid(&mut self, uuid: StrPtr) -> Option<NonNull<Canvas>> {
        // SAFETY: as `type_is_scene`; a canvas comes back with a new
        // reference.
        NonNull::new(unsafe { obs_source_load_entry_canvas_by_uuid(uuid.0) })
    }
    fn main_canvas_ref(&mut self) -> Option<NonNull<Canvas>> {
        // SAFETY: the live core's main canvas; a new reference or NULL.
        NonNull::new(unsafe { obs_source_load_entry_main_canvas_ref() })
    }
    fn create(
        &mut self,
        canvas: Option<NonNull<Canvas>>,
        id: StrPtr,
        name: StrPtr,
        uuid: StrPtr,
        settings: DataPtr,
        hotkeys: DataPtr,
        prev_ver: u32,
        is_private: bool,
    ) -> SourcePtr {
        // SAFETY: the canvas reference this load holds (or NULL), the
        // getters' strings and objects, live while the data is held.
        SourcePtr(unsafe {
            obs_source_load_entry_create(
                canvas_ptr(canvas),
                id.0,
                name.0,
                uuid.0,
                settings.0,
                hotkeys.0,
                prev_ver,
                is_private,
            )
        })
    }
    fn owns_info_id(&mut self, source: SourcePtr) -> bool {
        // SAFETY: the source this load created (the original dereferences
        // it the same way).
        unsafe { obs_source_load_entry_owns_info_id(source.0) }
    }
    fn set_unversioned_id(&mut self, source: SourcePtr, id: StrPtr) {
        // SAFETY: as `owns_info_id`; the id is the getter's string.
        unsafe { obs_source_load_entry_set_unversioned_id(source.0, id.0) }
    }
    fn canvas_release(&mut self, canvas: Option<NonNull<Canvas>>) {
        // SAFETY: drops this load's canvas reference once; NULL is ignored.
        unsafe { obs_source_load_entry_canvas_release(canvas_ptr(canvas)) }
    }
    fn data_release(&mut self, data: DataPtr) {
        // SAFETY: a reference this load owns; NULL is ignored by the callee.
        unsafe { obs_source_load_entry_data_release(data.0) }
    }
    fn output_flags(&mut self, source: SourcePtr) -> u32 {
        // SAFETY: as `owns_info_id`.
        unsafe { obs_source_load_entry_output_flags(source.0) }
    }
    fn set_volume(&mut self, source: SourcePtr, volume: f32) {
        // SAFETY: as `owns_info_id`.
        unsafe { obs_source_load_entry_set_volume(source.0, volume) }
    }
    fn set_balance(&mut self, source: SourcePtr, balance: f32) {
        // SAFETY: as `owns_info_id`.
        unsafe { obs_source_load_entry_set_balance(source.0, balance) }
    }
    fn set_sync_offset(&mut self, source: SourcePtr, offset: i64) {
        // SAFETY: as `owns_info_id`.
        unsafe { obs_source_load_entry_set_sync_offset(source.0, offset) }
    }
    fn set_audio_mixers(&mut self, source: SourcePtr, mixers: u32) {
        // SAFETY: as `owns_info_id`.
        unsafe { obs_source_load_entry_set_audio_mixers(source.0, mixers) }
    }
    fn default_flags(&mut self, source: SourcePtr) -> u32 {
        // SAFETY: as `owns_info_id`.
        unsafe { obs_source_load_entry_default_flags(source.0) }
    }
    fn set_flags(&mut self, source: SourcePtr, flags: u32) {
        // SAFETY: as `owns_info_id`.
        unsafe { obs_source_load_entry_set_flags(source.0, flags) }
    }
    fn set_enabled(&mut self, source: SourcePtr, enabled: bool) {
        // SAFETY: as `owns_info_id`.
        unsafe { obs_source_load_entry_set_enabled(source.0, enabled) }
    }
    fn set_muted(&mut self, source: SourcePtr, muted: bool) {
        // SAFETY: as `owns_info_id`.
        unsafe { obs_source_load_entry_set_muted(source.0, muted) }
    }
    fn enable_push_to_mute(&mut self, source: SourcePtr, enabled: bool) {
        // SAFETY: as `owns_info_id`.
        unsafe { obs_source_load_entry_enable_push_to_mute(source.0, enabled) }
    }
    fn set_push_to_mute_delay(&mut self, source: SourcePtr, delay: u64) {
        // SAFETY: as `owns_info_id`.
        unsafe { obs_source_load_entry_set_push_to_mute_delay(source.0, delay) }
    }
    fn enable_push_to_talk(&mut self, source: SourcePtr, enabled: bool) {
        // SAFETY: as `owns_info_id`.
        unsafe { obs_source_load_entry_enable_push_to_talk(source.0, enabled) }
    }
    fn set_push_to_talk_delay(&mut self, source: SourcePtr, delay: u64) {
        // SAFETY: as `owns_info_id`.
        unsafe { obs_source_load_entry_set_push_to_talk_delay(source.0, delay) }
    }
    fn set_deinterlace_mode(&mut self, source: SourcePtr, mode: i32) {
        // SAFETY: as `owns_info_id`; the adapter casts the int to the enum
        // as the original does.
        unsafe { obs_source_load_entry_set_deinterlace_mode(source.0, mode) }
    }
    fn set_deinterlace_field_order(&mut self, source: SourcePtr, order: i32) {
        // SAFETY: as `set_deinterlace_mode`.
        unsafe { obs_source_load_entry_set_deinterlace_field_order(source.0, order) }
    }
    fn set_monitoring_enabled(&mut self, source: SourcePtr, enabled: bool) {
        // SAFETY: as `owns_info_id`.
        unsafe { obs_source_load_entry_set_monitoring_enabled(source.0, enabled) }
    }
    fn private_settings(&mut self, source: SourcePtr) -> DataPtr {
        // SAFETY: as `owns_info_id`.
        DataPtr(unsafe { obs_source_load_entry_private_settings(source.0) })
    }
    fn set_private_settings(&mut self, source: SourcePtr, data: DataPtr) {
        // SAFETY: as `owns_info_id`; the source takes over this load's
        // reference, as in the original.
        unsafe { obs_source_load_entry_set_private_settings(source.0, data.0) }
    }
    fn is_null(&mut self, data: DataPtr) -> bool {
        data.0.is_null()
    }
    fn data_create(&mut self) -> DataPtr {
        // SAFETY: no precondition; the source will own the new data.
        DataPtr(unsafe { obs_source_load_entry_data_create() })
    }
    fn array_count(&mut self, array: ArrayPtr) -> usize {
        // SAFETY: the array reference this load holds.
        unsafe { obs_source_load_entry_array_count(array.0.as_ptr()) }
    }
    fn array_item(&mut self, array: ArrayPtr, index: usize) -> DataPtr {
        // SAFETY: as `array_count`, `index` below the count read.
        DataPtr(unsafe { obs_source_load_entry_array_item(array.0.as_ptr(), index) })
    }
    fn filter_add(&mut self, source: SourcePtr, filter: SourcePtr) {
        // SAFETY: the source and the filter this load created.
        unsafe { obs_source_load_entry_filter_add(source.0, filter.0) }
    }
    fn release(&mut self, source: SourcePtr) {
        // SAFETY: drops the filter's creation reference, once.
        unsafe { obs_source_load_entry_release(source.0) }
    }
    fn array_release(&mut self, array: ArrayPtr) {
        // SAFETY: drops this load's array reference, once.
        unsafe { obs_source_load_entry_array_release(array.0.as_ptr()) }
    }
}

/// `obs_load_source_type(source_data, is_private)`: a new source from its
/// saved data; the caller owns its reference.
///
/// # Safety
/// As for the C function: `source_data` is a live saved source's data on an
/// initialized core.
pub unsafe fn load_source_bridge(source_data: *mut Data, is_private: bool) -> *mut Source {
    load_source(&mut Adapters, DataPtr(source_data), is_private).0
}

/// # Safety
/// As [`load_source_bridge`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_load_source(source_data: *mut Data) -> *mut Source {
    // SAFETY: the caller's contract is load_source_bridge's.
    unsafe { load_source_bridge(source_data, false) }
}

/// # Safety
/// As [`load_source_bridge`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_load_private_source(source_data: *mut Data) -> *mut Source {
    // SAFETY: the caller's contract is load_source_bridge's.
    unsafe { load_source_bridge(source_data, true) }
}
