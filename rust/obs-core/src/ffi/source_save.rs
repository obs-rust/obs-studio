//! `obs_save_source()` (#6549) over the private adapters of
//! `libobs/obs-source-save-fields.c.h`: the source's layout, its getters,
//! its filter list and mutex and the data calls stay C. The order of every
//! read and call is the safe core's ([`crate::source_save`]).
//!
//! `EXPORT` in `obs.h`, so the shim is exported
//! (`libobs/cmake/rust-exports.d`).
use core::ffi::{CStr, c_char, c_int, c_longlong, c_void};
use core::ptr::NonNull;

use crate::source_save::{Host, save_source};

/// `obs_source_t`, opaque here.
pub type Source = c_void;
/// `obs_data_t`, opaque here.
pub type Data = c_void;
/// `obs_data_array_t`, opaque here.
pub type Array = c_void;
/// `obs_canvas_t`, opaque here.
pub type Canvas = c_void;

unsafe extern "C" {
    fn obs_source_save_array_create() -> *mut Array;
    fn obs_source_save_data_create() -> *mut Data;
    fn obs_source_save_settings(source: *mut Source) -> *mut Data;
    fn obs_source_save_hotkey_data(source: *const Source) -> *mut Data;
    fn obs_source_save_volume(source: *const Source) -> f32;
    fn obs_source_save_balance(source: *const Source) -> f32;
    fn obs_source_save_mixers(source: *const Source) -> u32;
    fn obs_source_save_sync(source: *const Source) -> i64;
    fn obs_source_save_flags(source: *const Source) -> u32;
    fn obs_source_save_name(source: *const Source) -> *const c_char;
    fn obs_source_save_uuid(source: *const Source) -> *const c_char;
    fn obs_source_save_unversioned_id(source: *const Source) -> *const c_char;
    fn obs_source_save_versioned_id(source: *const Source) -> *const c_char;
    fn obs_source_save_enabled(source: *const Source) -> bool;
    fn obs_source_save_muted(source: *const Source) -> bool;
    fn obs_source_save_push_to_mute(source: *mut Source) -> bool;
    fn obs_source_save_push_to_mute_delay(source: *mut Source) -> u64;
    fn obs_source_save_push_to_talk(source: *mut Source) -> bool;
    fn obs_source_save_push_to_talk_delay(source: *mut Source) -> u64;
    fn obs_source_save_monitoring(source: *const Source) -> bool;
    fn obs_source_save_deinterlace_mode(source: *const Source) -> c_int;
    fn obs_source_save_deinterlace_field_order(source: *const Source) -> c_int;
    fn obs_source_save_canvas(source: *const Source) -> *mut Canvas;
    fn obs_source_save_source_save(source: *mut Source);
    fn obs_source_save_hotkeys(source: *mut Source) -> *mut Data;
    fn obs_source_save_swap_hotkey_data(source: *mut Source, data: *mut Data) -> *mut Data;
    fn obs_source_save_data_release(data: *mut Data);
    fn obs_source_save_set_int(data: *mut Data, name: *const c_char, value: c_longlong);
    fn obs_source_save_set_string(data: *mut Data, name: *const c_char, value: *const c_char);
    fn obs_source_save_set_obj(data: *mut Data, name: *const c_char, obj: *mut Data);
    fn obs_source_save_set_double(data: *mut Data, name: *const c_char, value: f64);
    fn obs_source_save_set_bool(data: *mut Data, name: *const c_char, value: bool);
    fn obs_source_save_set_array(data: *mut Data, name: *const c_char, array: *mut Array);
    fn obs_source_save_canvas_uuid(canvas: *const Canvas) -> *const c_char;
    fn obs_source_save_canvas_release(canvas: *mut Canvas);
    fn obs_source_save_private_settings(source: *const Source) -> *mut Data;
    fn obs_source_save_is_transition(source: *const Source) -> bool;
    fn obs_source_save_transition_save(source: *mut Source, data: *mut Data);
    fn obs_source_save_filter_lock(source: *mut Source);
    fn obs_source_save_filter_unlock(source: *mut Source);
    fn obs_source_save_filter_count(source: *const Source) -> usize;
    fn obs_source_save_filter_at(source: *const Source, index: usize) -> *mut Source;
    fn obs_source_save_get_ref(source: *mut Source) -> *mut Source;
    fn obs_source_save_release(source: *mut Source);
    fn obs_source_save_array_push(array: *mut Array, data: *mut Data);
    fn obs_source_save_array_release(array: *mut Array);
}

/// A source handle as the C passes it (never dereferenced here).
#[derive(Clone, Copy)]
pub struct SourcePtr(*mut Source);
/// A data handle as the C passes it (may be NULL).
#[derive(Clone, Copy)]
pub struct DataPtr(*mut Data);
/// An array handle.
#[derive(Clone, Copy)]
pub struct ArrayPtr(*mut Array);
/// A C string as the C passes it (may be NULL).
#[derive(Clone, Copy)]
pub struct StrPtr(*const c_char);

/// The adapters on a live source. Every call below has the original's
/// contract: the caller keeps `source` (and each filter it hands out) live
/// for the call, and every handle passed back is one an adapter returned.
struct Adapters;

impl Host for Adapters {
    type Source = SourcePtr;
    type Data = DataPtr;
    type Array = ArrayPtr;
    type Canvas = NonNull<Canvas>;
    type Str = StrPtr;

    fn array_create(&mut self) -> ArrayPtr {
        // SAFETY: no precondition; this save owns the new array.
        ArrayPtr(unsafe { obs_source_save_array_create() })
    }
    fn data_create(&mut self) -> DataPtr {
        // SAFETY: no precondition; the caller will own the new data.
        DataPtr(unsafe { obs_source_save_data_create() })
    }
    fn settings(&mut self, source: SourcePtr) -> DataPtr {
        // SAFETY: a live source (the caller's contract).
        DataPtr(unsafe { obs_source_save_settings(source.0) })
    }
    fn hotkey_data(&mut self, source: SourcePtr) -> DataPtr {
        // SAFETY: as `settings`.
        DataPtr(unsafe { obs_source_save_hotkey_data(source.0) })
    }
    fn volume(&mut self, source: SourcePtr) -> f32 {
        // SAFETY: as `settings`.
        unsafe { obs_source_save_volume(source.0) }
    }
    fn balance(&mut self, source: SourcePtr) -> f32 {
        // SAFETY: as `settings`.
        unsafe { obs_source_save_balance(source.0) }
    }
    fn mixers(&mut self, source: SourcePtr) -> u32 {
        // SAFETY: as `settings`.
        unsafe { obs_source_save_mixers(source.0) }
    }
    fn sync_offset(&mut self, source: SourcePtr) -> i64 {
        // SAFETY: as `settings`.
        unsafe { obs_source_save_sync(source.0) }
    }
    fn flags(&mut self, source: SourcePtr) -> u32 {
        // SAFETY: as `settings`.
        unsafe { obs_source_save_flags(source.0) }
    }
    fn name(&mut self, source: SourcePtr) -> StrPtr {
        // SAFETY: as `settings`.
        StrPtr(unsafe { obs_source_save_name(source.0) })
    }
    fn uuid(&mut self, source: SourcePtr) -> StrPtr {
        // SAFETY: as `settings`.
        StrPtr(unsafe { obs_source_save_uuid(source.0) })
    }
    fn unversioned_id(&mut self, source: SourcePtr) -> StrPtr {
        // SAFETY: as `settings`.
        StrPtr(unsafe { obs_source_save_unversioned_id(source.0) })
    }
    fn versioned_id(&mut self, source: SourcePtr) -> StrPtr {
        // SAFETY: as `settings`.
        StrPtr(unsafe { obs_source_save_versioned_id(source.0) })
    }
    fn enabled(&mut self, source: SourcePtr) -> bool {
        // SAFETY: as `settings`.
        unsafe { obs_source_save_enabled(source.0) }
    }
    fn muted(&mut self, source: SourcePtr) -> bool {
        // SAFETY: as `settings`.
        unsafe { obs_source_save_muted(source.0) }
    }
    fn push_to_mute(&mut self, source: SourcePtr) -> bool {
        // SAFETY: as `settings`.
        unsafe { obs_source_save_push_to_mute(source.0) }
    }
    fn push_to_mute_delay(&mut self, source: SourcePtr) -> u64 {
        // SAFETY: as `settings`.
        unsafe { obs_source_save_push_to_mute_delay(source.0) }
    }
    fn push_to_talk(&mut self, source: SourcePtr) -> bool {
        // SAFETY: as `settings`.
        unsafe { obs_source_save_push_to_talk(source.0) }
    }
    fn push_to_talk_delay(&mut self, source: SourcePtr) -> u64 {
        // SAFETY: as `settings`.
        unsafe { obs_source_save_push_to_talk_delay(source.0) }
    }
    fn monitoring(&mut self, source: SourcePtr) -> bool {
        // SAFETY: as `settings`.
        unsafe { obs_source_save_monitoring(source.0) }
    }
    fn deinterlace_mode(&mut self, source: SourcePtr) -> i32 {
        // SAFETY: as `settings`.
        unsafe { obs_source_save_deinterlace_mode(source.0) }
    }
    fn deinterlace_field_order(&mut self, source: SourcePtr) -> i32 {
        // SAFETY: as `settings`.
        unsafe { obs_source_save_deinterlace_field_order(source.0) }
    }
    fn canvas(&mut self, source: SourcePtr) -> Option<NonNull<Canvas>> {
        // SAFETY: as `settings`; a canvas comes back with a new reference.
        NonNull::new(unsafe { obs_source_save_canvas(source.0) })
    }
    fn source_save(&mut self, source: SourcePtr) {
        // SAFETY: as `settings`; the callback may run plugin code.
        unsafe { obs_source_save_source_save(source.0) }
    }
    fn hotkeys_save(&mut self, source: SourcePtr) -> Option<DataPtr> {
        // SAFETY: as `settings`.
        let data = unsafe { obs_source_save_hotkeys(source.0) };
        (!data.is_null()).then_some(DataPtr(data))
    }
    fn swap_hotkey_data(&mut self, source: SourcePtr, data: DataPtr) -> DataPtr {
        // SAFETY: as `settings`; the source takes over the new data's
        // reference and hands back the replaced one's, as in the original.
        DataPtr(unsafe { obs_source_save_swap_hotkey_data(source.0, data.0) })
    }
    fn data_release(&mut self, data: DataPtr) {
        // SAFETY: a reference this save owns (NULL is ignored by the callee).
        unsafe { obs_source_save_data_release(data.0) }
    }
    fn set_int(&mut self, data: DataPtr, name: &'static CStr, value: i64) {
        // SAFETY: this save's data and a NUL-terminated key.
        unsafe { obs_source_save_set_int(data.0, name.as_ptr(), value) }
    }
    fn set_string(&mut self, data: DataPtr, name: &'static CStr, value: StrPtr) {
        // SAFETY: as `set_int`; the value is the getter's, unchanged.
        unsafe { obs_source_save_set_string(data.0, name.as_ptr(), value.0) }
    }
    fn set_obj(&mut self, data: DataPtr, name: &'static CStr, obj: DataPtr) {
        // SAFETY: as `set_int`; the object is one this save read.
        unsafe { obs_source_save_set_obj(data.0, name.as_ptr(), obj.0) }
    }
    fn set_double(&mut self, data: DataPtr, name: &'static CStr, value: f64) {
        // SAFETY: as `set_int`.
        unsafe { obs_source_save_set_double(data.0, name.as_ptr(), value) }
    }
    fn set_bool(&mut self, data: DataPtr, name: &'static CStr, value: bool) {
        // SAFETY: as `set_int`.
        unsafe { obs_source_save_set_bool(data.0, name.as_ptr(), value) }
    }
    fn set_array(&mut self, data: DataPtr, name: &'static CStr, array: ArrayPtr) {
        // SAFETY: as `set_int`; this save's own array.
        unsafe { obs_source_save_set_array(data.0, name.as_ptr(), array.0) }
    }
    fn canvas_uuid(&mut self, canvas: NonNull<Canvas>) -> StrPtr {
        // SAFETY: the canvas reference this save holds.
        StrPtr(unsafe { obs_source_save_canvas_uuid(canvas.as_ptr()) })
    }
    fn canvas_release(&mut self, canvas: NonNull<Canvas>) {
        // SAFETY: drops the reference `canvas` returned, once.
        unsafe { obs_source_save_canvas_release(canvas.as_ptr()) }
    }
    fn private_settings(&mut self, source: SourcePtr) -> DataPtr {
        // SAFETY: as `settings`.
        DataPtr(unsafe { obs_source_save_private_settings(source.0) })
    }
    fn is_transition(&mut self, source: SourcePtr) -> bool {
        // SAFETY: as `settings`.
        unsafe { obs_source_save_is_transition(source.0) }
    }
    fn transition_save(&mut self, source: SourcePtr, data: DataPtr) {
        // SAFETY: a live transition and this save's data.
        unsafe { obs_source_save_transition_save(source.0, data.0) }
    }
    fn filter_lock(&mut self, source: SourcePtr) {
        // SAFETY: the live source's initialized filter mutex.
        unsafe { obs_source_save_filter_lock(source.0) }
    }
    fn filter_unlock(&mut self, source: SourcePtr) {
        // SAFETY: paired with this save's own `filter_lock`.
        unsafe { obs_source_save_filter_unlock(source.0) }
    }
    fn filter_count(&mut self, source: SourcePtr) -> usize {
        // SAFETY: read under the filter mutex.
        unsafe { obs_source_save_filter_count(source.0) }
    }
    fn filter_at(&mut self, source: SourcePtr, index: usize) -> SourcePtr {
        // SAFETY: under the filter mutex, `index` below the count just read.
        SourcePtr(unsafe { obs_source_save_filter_at(source.0, index) })
    }
    fn get_ref(&mut self, source: SourcePtr) -> Option<SourcePtr> {
        // SAFETY: a listed filter, live while the filter mutex is held.
        let filter = unsafe { obs_source_save_get_ref(source.0) };
        (!filter.is_null()).then_some(SourcePtr(filter))
    }
    fn release(&mut self, source: SourcePtr) {
        // SAFETY: drops the reference `get_ref` took, once.
        unsafe { obs_source_save_release(source.0) }
    }
    fn array_push(&mut self, array: ArrayPtr, data: DataPtr) {
        // SAFETY: this save's array and a filter's new save.
        unsafe { obs_source_save_array_push(array.0, data.0) }
    }
    fn array_release(&mut self, array: ArrayPtr) {
        // SAFETY: drops this save's array reference, once.
        unsafe { obs_source_save_array_release(array.0) }
    }
}

/// `obs_save_source(source)`: a new data holding the source's state, its
/// hotkeys and its filters' saves.
///
/// # Safety
/// As for the C function: `source` is a live source, and so is every filter
/// on its list while its filter mutex is held.
pub unsafe fn save_source_bridge(source: *mut Source) -> *mut Data {
    save_source(&mut Adapters, SourcePtr(source)).0
}

/// # Safety
/// As [`save_source_bridge`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_save_source(source: *mut Source) -> *mut Data {
    // SAFETY: the caller's contract is save_source_bridge's.
    unsafe { save_source_bridge(source) }
}
