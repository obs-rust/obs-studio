//! The canvas lifecycle over C-owned state: the canvas allocation and its
//! context, the view, the mix and its list, the source list and its mutex,
//! the core's tables, the signal arrays, the saved data and the log, behind
//! the private adapters of `libobs/obs-canvas-lifecycle-fields.c.h`.
//!
//! `obs_create_main_canvas()`, `obs_canvas_destroy()` and
//! `obs_canvas_reset_video_internal()` are declared in `obs-internal.h`
//! without `EXPORT`, so their shims stay hidden
//! (`rust-hidden.d/obs-core-canvas_lifecycle.txt`): the core calls the main
//! entry, the context control's destroy callback and the video reset entry
//! call the other two. `obs_canvas_create()`, `obs_canvas_create_private()`,
//! `obs_save_canvas()` and `obs_load_canvas()` keep their public `EXPORT`
//! (`rust-exports.d/obs-core-canvas_lifecycle.txt`). The creator itself is a
//! private safe function; no symbol moves for it.
//!
//! No read, store, lock, free, log line or libobs call happens here: each
//! one is one adapter call, in the safe core's order
//! ([`crate::canvas_lifecycle`]).
use core::ffi::{c_char, c_void};

use crate::canvas_lifecycle::{self, Host};

unsafe extern "C" {
    fn obs_canvas_lifecycle_alloc() -> *mut c_void;
    fn obs_canvas_lifecycle_free(canvas: *mut c_void);
    fn obs_canvas_lifecycle_set_flags(canvas: *mut c_void, flags: u32);
    fn obs_canvas_lifecycle_context_init(
        canvas: *mut c_void,
        name: *const c_char,
        uuid: *const c_char,
        private: bool,
    ) -> bool;
    fn obs_canvas_lifecycle_context_free(canvas: *mut c_void);
    fn obs_canvas_lifecycle_add_signals(canvas: *mut c_void) -> bool;
    fn obs_canvas_lifecycle_init_mutex(canvas: *mut c_void) -> bool;
    fn obs_canvas_lifecycle_view_init(canvas: *mut c_void, main_view: bool);
    fn obs_canvas_lifecycle_init_control(canvas: *mut c_void);
    fn obs_canvas_lifecycle_store_info(canvas: *mut c_void, info: *const c_void);
    fn obs_canvas_lifecycle_create_mix(canvas: *mut c_void);
    fn obs_canvas_lifecycle_insert_uuid(canvas: *mut c_void);
    fn obs_canvas_lifecycle_insert_name(canvas: *mut c_void);
    fn obs_canvas_lifecycle_signal_create(canvas: *mut c_void);
    fn obs_canvas_lifecycle_log_created(canvas: *mut c_void, private: bool);
    fn obs_canvas_lifecycle_signal_destroy(canvas: *mut c_void);
    fn obs_canvas_lifecycle_clear_mix(canvas: *mut c_void);
    fn obs_canvas_lifecycle_on_media_thread() -> bool;
    fn obs_canvas_lifecycle_mixes_held() -> bool;
    fn obs_canvas_lifecycle_queue_destroy(canvas: *mut c_void) -> bool;
    fn obs_canvas_lifecycle_lock_sources(canvas: *mut c_void);
    fn obs_canvas_lifecycle_unlock_sources(canvas: *mut c_void);
    fn obs_canvas_lifecycle_source_head(canvas: *mut c_void) -> *mut c_void;
    fn obs_canvas_lifecycle_hash_clear_sources(canvas: *mut c_void);
    fn obs_canvas_lifecycle_source_next(source: *mut c_void) -> *mut c_void;
    fn obs_canvas_lifecycle_source_waits_on_canvas(
        source: *mut c_void,
        canvas: *const c_void,
    ) -> bool;
    fn obs_canvas_lifecycle_source_wait_on_global(source: *mut c_void);
    fn obs_canvas_lifecycle_source_unlisted(source: *mut c_void);
    fn obs_canvas_lifecycle_source_is_scene(source: *mut c_void) -> bool;
    fn obs_canvas_lifecycle_source_release(source: *mut c_void);
    fn obs_canvas_lifecycle_remove_uuid(canvas: *mut c_void);
    fn obs_canvas_lifecycle_is_private(canvas: *const c_void) -> bool;
    fn obs_canvas_lifecycle_remove_name(canvas: *mut c_void);
    fn obs_canvas_lifecycle_log_destroyed(canvas: *mut c_void);
    fn obs_canvas_lifecycle_destroy_mutex(canvas: *mut c_void);
    fn obs_canvas_lifecycle_view_free(canvas: *mut c_void);
    fn obs_canvas_lifecycle_signal_video_reset(canvas: *mut c_void);
    fn obs_canvas_lifecycle_has_mix(canvas: *const c_void) -> bool;
    fn obs_canvas_lifecycle_data_create() -> *mut c_void;
    fn obs_canvas_lifecycle_save_name(canvas: *mut c_void, data: *mut c_void);
    fn obs_canvas_lifecycle_save_uuid(canvas: *mut c_void, data: *mut c_void);
    fn obs_canvas_lifecycle_save_private(canvas: *mut c_void, data: *mut c_void);
    fn obs_canvas_lifecycle_save_flags(canvas: *mut c_void, data: *mut c_void);
    fn obs_canvas_lifecycle_load_name(data: *mut c_void) -> *const c_char;
    fn obs_canvas_lifecycle_load_uuid(data: *mut c_void) -> *const c_char;
    fn obs_canvas_lifecycle_load_private(data: *mut c_void) -> bool;
    fn obs_canvas_lifecycle_load_flags(data: *mut c_void) -> i64;
    fn obs_canvas_lifecycle_main_name() -> *const c_char;
    fn obs_canvas_lifecycle_main_uuid() -> *const c_char;
}

/// One call, with no state of its own: every adapter takes the caller's
/// handles.
struct Live;

// Every adapter call below takes the same handle the ABI caller passed, as
// the original used it; each is one access of it or of the core, or one call.
impl Host for Live {
    type Canvas = *mut c_void;
    type Info = *const c_void;
    type Data = *mut c_void;
    type Str = *const c_char;
    type Source = *mut c_void;

    fn allocate(&mut self) -> *mut c_void {
        // SAFETY: one libobs allocation of the C-owned canvas layout.
        unsafe { obs_canvas_lifecycle_alloc() }
    }
    fn free(&mut self, canvas: *mut c_void) {
        // SAFETY: the allocation `allocate` made, freed once, as in C.
        unsafe { obs_canvas_lifecycle_free(canvas) }
    }
    fn set_flags(&mut self, canvas: *mut c_void, flags: u32) {
        // SAFETY: the live allocation from `allocate`.
        unsafe { obs_canvas_lifecycle_set_flags(canvas, flags) }
    }
    fn flags(&mut self, canvas: *mut c_void) -> u32 {
        // SAFETY: the live canvas the caller passed.
        unsafe { super::canvas_flags_getter::obs_canvas_get_flags(canvas) }
    }
    fn context_init(
        &mut self,
        canvas: *mut c_void,
        name: *const c_char,
        uuid: *const c_char,
        private: bool,
    ) -> bool {
        // SAFETY: the live allocation; both names are NULL or NUL-terminated
        // and borrowed for this call, as in C.
        unsafe { obs_canvas_lifecycle_context_init(canvas, name, uuid, private) }
    }
    fn context_free(&mut self, canvas: *mut c_void) {
        // SAFETY: the live canvas's initialized context, freed once.
        unsafe { obs_canvas_lifecycle_context_free(canvas) }
    }
    fn add_signals(&mut self, canvas: *mut c_void) -> bool {
        // SAFETY: the live canvas's initialized context.
        unsafe { obs_canvas_lifecycle_add_signals(canvas) }
    }
    fn init_mutex(&mut self, canvas: *mut c_void) -> bool {
        // SAFETY: the live canvas's zeroed sources_mutex, initialized once.
        unsafe { obs_canvas_lifecycle_init_mutex(canvas) }
    }
    fn view_init(&mut self, canvas: *mut c_void, main_view: bool) {
        // SAFETY: the live canvas's zeroed view, initialized once.
        unsafe { obs_canvas_lifecycle_view_init(canvas, main_view) }
    }
    fn init_control(&mut self, canvas: *mut c_void) {
        // SAFETY: the live canvas and its context; the control names the
        // hidden destroy export.
        unsafe { obs_canvas_lifecycle_init_control(canvas) }
    }
    fn store_info(&mut self, canvas: *mut c_void, info: *const c_void) {
        // SAFETY: the live canvas and the caller's non-null video info, one
        // copy, as in C.
        unsafe { obs_canvas_lifecycle_store_info(canvas, info) }
    }
    fn create_mix(&mut self, canvas: *mut c_void) {
        // SAFETY: the live canvas with its stored info and view; the core's
        // mix list and mutex are live, as the original requires.
        unsafe { obs_canvas_lifecycle_create_mix(canvas) }
    }
    fn insert_uuid(&mut self, canvas: *mut c_void) {
        // SAFETY: the live canvas and the core's canvas tables.
        unsafe { obs_canvas_lifecycle_insert_uuid(canvas) }
    }
    fn insert_name(&mut self, canvas: *mut c_void) {
        // SAFETY: as in `insert_uuid`.
        unsafe { obs_canvas_lifecycle_insert_name(canvas) }
    }
    fn signal_create(&mut self, canvas: *mut c_void) {
        // SAFETY: the live canvas, its signals and the core's signal handler.
        unsafe { obs_canvas_lifecycle_signal_create(canvas) }
    }
    fn log_created(&mut self, canvas: *mut c_void, private: bool) {
        // SAFETY: the live canvas's context name and uuid.
        unsafe { obs_canvas_lifecycle_log_created(canvas, private) }
    }
    fn signal_destroy(&mut self, canvas: *mut c_void) {
        // SAFETY: the live canvas whose destroy is running.
        unsafe { obs_canvas_lifecycle_signal_destroy(canvas) }
    }
    fn clear_mix(&mut self, canvas: *mut c_void) {
        // SAFETY: the live canvas and the core's mix list, as the original.
        unsafe { obs_canvas_lifecycle_clear_mix(canvas) }
    }
    fn lock_sources(&mut self, canvas: *mut c_void) {
        // SAFETY: the live canvas's initialized, recursive sources_mutex.
        unsafe { obs_canvas_lifecycle_lock_sources(canvas) }
    }
    fn unlock_sources(&mut self, canvas: *mut c_void) {
        // SAFETY: locked by `lock_sources` on this thread.
        unsafe { obs_canvas_lifecycle_unlock_sources(canvas) }
    }
    fn source_unlisted(&mut self, source: *mut c_void) {
        // SAFETY: a source this walk took from the locked list; it cannot be
        // freed before it sees this.
        unsafe { obs_canvas_lifecycle_source_unlisted(source) }
    }
    fn source_head(&mut self, canvas: *mut c_void) -> Option<*mut c_void> {
        // SAFETY: the live canvas's source hash head.
        let head = unsafe { obs_canvas_lifecycle_source_head(canvas) };
        (!head.is_null()).then_some(head)
    }
    fn hash_clear_sources(&mut self, canvas: *mut c_void) {
        // SAFETY: the live canvas's source hash, emptied once.
        unsafe { obs_canvas_lifecycle_hash_clear_sources(canvas) }
    }
    fn source_next(&mut self, source: *mut c_void) -> Option<*mut c_void> {
        // SAFETY: a source the canvas list held before the clear.
        let next = unsafe { obs_canvas_lifecycle_source_next(source) };
        (!next.is_null()).then_some(next)
    }
    fn source_waits_on_canvas(&mut self, source: *mut c_void, canvas: *mut c_void) -> bool {
        // SAFETY: the source and the live canvas whose mutex it may name.
        unsafe { obs_canvas_lifecycle_source_waits_on_canvas(source, canvas) }
    }
    fn source_wait_on_global(&mut self, source: *mut c_void) {
        // SAFETY: the source just found waiting on the canvas being freed.
        unsafe { obs_canvas_lifecycle_source_wait_on_global(source) }
    }
    fn source_is_scene(&mut self, source: *mut c_void) -> bool {
        // SAFETY: a source from the locked list, not yet marked unlisted.
        unsafe { obs_canvas_lifecycle_source_is_scene(source) }
    }
    fn release_source(&mut self, source: *mut c_void) {
        // SAFETY: the scene source whose strong reference the canvas holds.
        unsafe { obs_canvas_lifecycle_source_release(source) }
    }
    fn remove_uuid(&mut self, canvas: *mut c_void) {
        // SAFETY: the live canvas and the core's canvas tables.
        unsafe { obs_canvas_lifecycle_remove_uuid(canvas) }
    }
    fn is_private(&mut self, canvas: *mut c_void) -> bool {
        // SAFETY: the live canvas's context.
        unsafe { obs_canvas_lifecycle_is_private(canvas) }
    }
    fn remove_name(&mut self, canvas: *mut c_void) {
        // SAFETY: as in `remove_uuid`.
        unsafe { obs_canvas_lifecycle_remove_name(canvas) }
    }
    fn log_destroyed(&mut self, canvas: *mut c_void) {
        // SAFETY: the live canvas's context name and uuid.
        unsafe { obs_canvas_lifecycle_log_destroyed(canvas) }
    }
    fn wait_for_size_reads(&mut self) {
        crate::canvas_size_gate::CANVAS_SIZES.wait_for_readers();
    }
    fn on_media_thread(&mut self) -> bool {
        // SAFETY: reads this thread's flags.
        unsafe { obs_canvas_lifecycle_on_media_thread() }
    }
    fn mixes_held(&mut self) -> bool {
        // SAFETY: the initialized core's mutex, given back at once.
        unsafe { obs_canvas_lifecycle_mixes_held() }
    }
    fn queue_destroy(&mut self, canvas: *mut c_void) -> bool {
        // SAFETY: the canvas has no reference left, so only the queued
        // destroy still owns it.
        unsafe { obs_canvas_lifecycle_queue_destroy(canvas) }
    }
    fn destroy_mutex(&mut self, canvas: *mut c_void) {
        // SAFETY: the live canvas's initialized sources_mutex, destroyed once.
        unsafe { obs_canvas_lifecycle_destroy_mutex(canvas) }
    }
    fn view_free(&mut self, canvas: *mut c_void) {
        // SAFETY: the live canvas's initialized view, freed once.
        unsafe { obs_canvas_lifecycle_view_free(canvas) }
    }
    fn signal_video_reset(&mut self, canvas: *mut c_void) {
        // SAFETY: the live canvas, its signals and the core's signal handler.
        unsafe { obs_canvas_lifecycle_signal_video_reset(canvas) }
    }
    fn has_mix(&mut self, canvas: *mut c_void) -> bool {
        // SAFETY: the live canvas's mix slot.
        unsafe { obs_canvas_lifecycle_has_mix(canvas) }
    }
    fn data_create(&mut self) -> Option<*mut c_void> {
        // SAFETY: one data object, owned by the caller, as in C.
        let data = unsafe { obs_canvas_lifecycle_data_create() };
        (!data.is_null()).then_some(data)
    }
    fn save_name(&mut self, canvas: *mut c_void, data: *mut c_void) {
        // SAFETY: the live canvas's context name and the data object.
        unsafe { obs_canvas_lifecycle_save_name(canvas, data) }
    }
    fn save_uuid(&mut self, canvas: *mut c_void, data: *mut c_void) {
        // SAFETY: the live canvas's context uuid and the data object.
        unsafe { obs_canvas_lifecycle_save_uuid(canvas, data) }
    }
    fn save_private(&mut self, canvas: *mut c_void, data: *mut c_void) {
        // SAFETY: the live canvas's context privacy and the data object.
        unsafe { obs_canvas_lifecycle_save_private(canvas, data) }
    }
    fn save_flags(&mut self, canvas: *mut c_void, data: *mut c_void) {
        // SAFETY: the live canvas's flags and the data object.
        unsafe { obs_canvas_lifecycle_save_flags(canvas, data) }
    }
    fn load_name(&mut self, data: *mut c_void) -> *const c_char {
        // SAFETY: the data object the caller passed.
        unsafe { obs_canvas_lifecycle_load_name(data) }
    }
    fn load_uuid(&mut self, data: *mut c_void) -> *const c_char {
        // SAFETY: as in `load_name`.
        unsafe { obs_canvas_lifecycle_load_uuid(data) }
    }
    fn load_private(&mut self, data: *mut c_void) -> bool {
        // SAFETY: as in `load_name`.
        unsafe { obs_canvas_lifecycle_load_private(data) }
    }
    fn load_flags(&mut self, data: *mut c_void) -> i64 {
        // SAFETY: as in `load_name`.
        unsafe { obs_canvas_lifecycle_load_flags(data) }
    }
    fn main_name(&mut self) -> *const c_char {
        // SAFETY: the static name the C creator used.
        unsafe { obs_canvas_lifecycle_main_name() }
    }
    fn main_uuid(&mut self) -> *const c_char {
        // SAFETY: the static uuid the C creator used.
        unsafe { obs_canvas_lifecycle_main_uuid() }
    }
    fn null_str(&mut self) -> *const c_char {
        core::ptr::null()
    }
}

/// # Safety
/// As for the C function: `name` is NULL or NUL-terminated; `ovi` is NULL or
/// a valid video info; the core is initialized and owns its canvas tables,
/// mix list and signal handler.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_canvas_create(
    name: *const c_char,
    ovi: *mut c_void,
    flags: u32,
) -> *mut c_void {
    let mut live = Live;
    let info = (!ovi.is_null()).then_some(ovi.cast_const());
    canvas_lifecycle::create(&mut live, name, info, flags).unwrap_or(core::ptr::null_mut())
}

/// # Safety
/// As for the C function: `name` is NULL or NUL-terminated; `ovi` is NULL or
/// a valid video info; the core is initialized and owns its canvas tables,
/// mix list and signal handler.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_canvas_create_private(
    name: *const c_char,
    ovi: *mut c_void,
    flags: u32,
) -> *mut c_void {
    let mut live = Live;
    let info = (!ovi.is_null()).then_some(ovi.cast_const());
    canvas_lifecycle::create_private(&mut live, name, info, flags).unwrap_or(core::ptr::null_mut())
}

/// # Safety
/// As for the C function: the core is initialized and owns its canvas
/// tables, mix list and signal handler.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_create_main_canvas() -> *mut c_void {
    let mut live = Live;
    canvas_lifecycle::create_main(&mut live).unwrap_or(core::ptr::null_mut())
}

/// # Safety
/// As for the C function: `canvas` is a live canvas whose last strong
/// reference is gone; the core and its tables are live, and synchronous
/// signal callbacks follow the original lifetimes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_canvas_destroy(canvas: *mut c_void) {
    let mut live = Live;
    canvas_lifecycle::destroy(&mut live, canvas);
}

/// # Safety
/// As for the C function: `canvas` is a live canvas allowed to reset, `ovi`
/// is a valid video info, the core is initialized and owns its mix list, and
/// the synchronous callbacks follow the original lifetimes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_canvas_reset_video_internal(
    canvas: *mut c_void,
    ovi: *mut c_void,
) -> bool {
    let mut live = Live;
    canvas_lifecycle::reset_video_internal(&mut live, canvas, ovi.cast_const())
}

/// # Safety
/// As for the C function: `canvas` is a live canvas; the returned data
/// object is a new reference the caller owns.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_save_canvas(canvas: *mut c_void) -> *mut c_void {
    let mut live = Live;
    canvas_lifecycle::save(&mut live, canvas).unwrap_or(core::ptr::null_mut())
}

/// # Safety
/// As for the C function: `data` is a live data object; the core is
/// initialized and owns its canvas tables, mix list and signal handler.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_load_canvas(data: *mut c_void) -> *mut c_void {
    let mut live = Live;
    canvas_lifecycle::load(&mut live, data).unwrap_or(core::ptr::null_mut())
}
