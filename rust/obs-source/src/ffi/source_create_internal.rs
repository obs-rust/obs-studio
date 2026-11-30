//! `obs_source_create_internal_entry()`, the hidden wrapper of the static
//! `obs_source_create_internal()` that every public source constructor
//! calls (no `EXPORT`; hidden through `rust-hidden.d`). Every allocation,
//! read, store, log line and call stays behind the adapters of
//! `obs-source-create-internal-fields.c.h`.
use core::ffi::{c_char, c_void};
use core::ptr;

use crate::source_create_internal::{self, SourceCreateInternal};

unsafe extern "C" {
    fn obs_source_create_internal_alloc() -> *mut c_void;
    fn obs_source_create_internal_find_info(id: *const c_char) -> *const c_void;
    fn obs_source_create_internal_log_not_found(id: *const c_char);
    fn obs_source_create_internal_set_unknown_id(source: *mut c_void, id: *const c_char);
    fn obs_source_create_internal_set_owns_info_id(source: *mut c_void);
    fn obs_source_create_internal_set_unknown_unversioned_id(source: *mut c_void);
    fn obs_source_create_internal_copy_info(source: *mut c_void, info: *const c_void);
    fn obs_source_create_internal_info_type(info: *const c_void) -> u32;
    fn obs_source_create_internal_set_mute_unmute_key(source: *mut c_void);
    fn obs_source_create_internal_set_monitor_on_off_key(source: *mut c_void);
    fn obs_source_create_internal_set_push_to_mute_key(source: *mut c_void);
    fn obs_source_create_internal_set_push_to_talk_key(source: *mut c_void);
    fn obs_source_create_internal_set_last_obs_ver(source: *mut c_void, last_obs_ver: u32);
    fn obs_source_create_internal_init_context(
        source: *mut c_void,
        settings: *mut c_void,
        name: *const c_char,
        uuid: *const c_char,
        hotkey_data: *mut c_void,
        private: bool,
    ) -> bool;
    fn obs_source_create_internal_set_owner(source: *mut c_void, info: *const c_void);
    fn obs_source_create_internal_has_get_defaults(info: *const c_void) -> bool;
    fn obs_source_create_internal_get_defaults(source: *mut c_void, info: *const c_void);
    fn obs_source_create_internal_has_get_defaults2(info: *const c_void) -> bool;
    fn obs_source_create_internal_get_defaults2(source: *mut c_void, info: *const c_void);
    fn obs_source_create_internal_call_init(source: *mut c_void) -> bool;
    fn obs_source_create_internal_output_flags(source: *const c_void) -> u32;
    fn obs_source_create_internal_log_no_canvas();
    fn obs_source_create_internal_main_canvas() -> *mut c_void;
    fn obs_source_create_internal_init_audio_hotkeys(source: *mut c_void);
    fn obs_source_create_internal_set_flags_to_default(source: *mut c_void);
    fn obs_source_create_internal_set_enabled(source: *mut c_void);
    fn obs_source_create_internal_has_create(info: *const c_void) -> bool;
    fn obs_source_create_internal_create(source: *mut c_void, info: *const c_void);
    fn obs_source_create_internal_has_data(source: *const c_void) -> bool;
    fn obs_source_create_internal_log_create_failed(name: *const c_char);
    fn obs_source_create_internal_log_created(
        private: bool,
        name: *const c_char,
        id: *const c_char,
    );
    fn obs_source_create_internal_flags_changed(source: *const c_void) -> bool;
    fn obs_source_create_internal_clear_audio_is_duplicated(source: *mut c_void);
    fn obs_source_create_internal_call_finalize(source: *mut c_void, canvas: *mut c_void);
    fn obs_source_create_internal_signal_create_canvas(source: *mut c_void, canvas: *mut c_void);
    fn obs_source_create_internal_signal_create(source: *mut c_void);
    fn obs_source_create_internal_log_failed();
    fn obs_source_create_internal_destroy(source: *mut c_void);
}

/// A canvas the creation holds, compared by address.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Canvas(*mut c_void);

impl Canvas {
    fn from_raw(canvas: *mut c_void) -> Option<Self> {
        (!canvas.is_null()).then_some(Self(canvas))
    }

    fn into_raw(canvas: Option<Self>) -> *mut c_void {
        canvas.map_or(ptr::null_mut(), |canvas| canvas.0)
    }
}

/// The caller's arguments, the new source and the registered type info.
struct Live {
    id: *const c_char,
    name: *const c_char,
    uuid: *const c_char,
    settings: *mut c_void,
    hotkey_data: *mut c_void,
    last_obs_ver: u32,
    source: *mut c_void,
    info: *const c_void,
}

// Every adapter call below takes the source the core allocated, the
// registered type info it found (non-NULL wherever the core uses it) and
// the caller's arguments, as the original used them; each adapter is one
// allocation, read, store, log line or call.
impl SourceCreateInternal for Live {
    type Canvas = Canvas;

    fn alloc(&mut self) {
        // SAFETY: a zeroed allocation, through its adapter.
        self.source = unsafe { obs_source_create_internal_alloc() };
    }
    fn find_info(&mut self) -> bool {
        // SAFETY: the caller's id, as the original passed it.
        self.info = unsafe { obs_source_create_internal_find_info(self.id) };
        !self.info.is_null()
    }
    fn log_not_found(&mut self) {
        // SAFETY: the caller's id, as the original passed it.
        unsafe { obs_source_create_internal_log_not_found(self.id) }
    }
    fn set_unknown_id(&mut self) {
        // SAFETY: the new source and the caller's id.
        unsafe { obs_source_create_internal_set_unknown_id(self.source, self.id) }
    }
    fn set_owns_info_id(&mut self) {
        // SAFETY: the new source.
        unsafe { obs_source_create_internal_set_owns_info_id(self.source) }
    }
    fn set_unknown_unversioned_id(&mut self) {
        // SAFETY: the new source.
        unsafe { obs_source_create_internal_set_unknown_unversioned_id(self.source) }
    }
    fn copy_info(&mut self) {
        // SAFETY: the new source and the registered info found.
        unsafe { obs_source_create_internal_copy_info(self.source, self.info) }
    }
    fn info_type(&mut self) -> u32 {
        // SAFETY: the registered info found.
        unsafe { obs_source_create_internal_info_type(self.info) }
    }
    fn set_mute_unmute_key(&mut self) {
        // SAFETY: the new source.
        unsafe { obs_source_create_internal_set_mute_unmute_key(self.source) }
    }
    fn set_monitor_on_off_key(&mut self) {
        // SAFETY: the new source.
        unsafe { obs_source_create_internal_set_monitor_on_off_key(self.source) }
    }
    fn set_push_to_mute_key(&mut self) {
        // SAFETY: the new source.
        unsafe { obs_source_create_internal_set_push_to_mute_key(self.source) }
    }
    fn set_push_to_talk_key(&mut self) {
        // SAFETY: the new source.
        unsafe { obs_source_create_internal_set_push_to_talk_key(self.source) }
    }
    fn set_last_obs_ver(&mut self) {
        // SAFETY: the new source.
        unsafe { obs_source_create_internal_set_last_obs_ver(self.source, self.last_obs_ver) }
    }
    fn init_context(&mut self, private: bool) -> bool {
        // SAFETY: the new source and the caller's arguments, as the
        // original passed them.
        unsafe {
            obs_source_create_internal_init_context(
                self.source,
                self.settings,
                self.name,
                self.uuid,
                self.hotkey_data,
                private,
            )
        }
    }
    fn set_owner(&mut self) {
        // SAFETY: the new source and the registered info found.
        unsafe { obs_source_create_internal_set_owner(self.source, self.info) }
    }
    fn has_get_defaults(&mut self) -> bool {
        // SAFETY: the registered info found.
        unsafe { obs_source_create_internal_has_get_defaults(self.info) }
    }
    fn get_defaults(&mut self) {
        // SAFETY: the new source and the registered info, whose callback
        // the core just found set.
        unsafe { obs_source_create_internal_get_defaults(self.source, self.info) }
    }
    fn has_get_defaults2(&mut self) -> bool {
        // SAFETY: the registered info found.
        unsafe { obs_source_create_internal_has_get_defaults2(self.info) }
    }
    fn get_defaults2(&mut self) {
        // SAFETY: the new source and the registered info, whose callback
        // the core just found set.
        unsafe { obs_source_create_internal_get_defaults2(self.source, self.info) }
    }
    fn init(&mut self) -> bool {
        // SAFETY: the new source, its context initialized.
        unsafe { obs_source_create_internal_call_init(self.source) }
    }
    fn output_flags(&mut self) -> u32 {
        // SAFETY: the new source.
        unsafe { obs_source_create_internal_output_flags(self.source) }
    }
    fn log_no_canvas(&mut self) {
        // SAFETY: a constant log line, through its adapter.
        unsafe { obs_source_create_internal_log_no_canvas() }
    }
    fn main_canvas(&mut self) -> Option<Canvas> {
        // SAFETY: the core's main canvas pointer, read through its adapter.
        Canvas::from_raw(unsafe { obs_source_create_internal_main_canvas() })
    }
    fn init_audio_hotkeys(&mut self) {
        // SAFETY: the new, initialized source.
        unsafe { obs_source_create_internal_init_audio_hotkeys(self.source) }
    }
    fn set_flags_to_default(&mut self) {
        // SAFETY: the new source.
        unsafe { obs_source_create_internal_set_flags_to_default(self.source) }
    }
    fn set_enabled(&mut self) {
        // SAFETY: the new source.
        unsafe { obs_source_create_internal_set_enabled(self.source) }
    }
    fn has_create(&mut self) -> bool {
        // SAFETY: the registered info found.
        unsafe { obs_source_create_internal_has_create(self.info) }
    }
    fn call_create(&mut self) {
        // SAFETY: the new source and the registered info, whose callback
        // the core just found set.
        unsafe { obs_source_create_internal_create(self.source, self.info) }
    }
    fn has_data(&mut self) -> bool {
        // SAFETY: the new source.
        unsafe { obs_source_create_internal_has_data(self.source) }
    }
    fn log_create_failed(&mut self) {
        // SAFETY: the caller's name, as the original passed it.
        unsafe { obs_source_create_internal_log_create_failed(self.name) }
    }
    fn log_created(&mut self, private: bool) {
        // SAFETY: the caller's name and id, as the original passed them.
        unsafe { obs_source_create_internal_log_created(private, self.name, self.id) }
    }
    fn flags_changed(&mut self) -> bool {
        // SAFETY: the new source.
        unsafe { obs_source_create_internal_flags_changed(self.source) }
    }
    fn clear_audio_is_duplicated(&mut self) {
        // SAFETY: the new source.
        unsafe { obs_source_create_internal_clear_audio_is_duplicated(self.source) }
    }
    fn finalize(&mut self, canvas: Option<Canvas>) {
        // SAFETY: the new source and the canvas the core chose.
        unsafe { obs_source_create_internal_call_finalize(self.source, Canvas::into_raw(canvas)) }
    }
    fn signal_create_canvas(&mut self, canvas: Canvas) {
        // SAFETY: the new source and its non-NULL canvas.
        unsafe { obs_source_create_internal_signal_create_canvas(self.source, canvas.0) }
    }
    fn signal_create(&mut self) {
        // SAFETY: the new source.
        unsafe { obs_source_create_internal_signal_create(self.source) }
    }
    fn log_failed(&mut self) {
        // SAFETY: a constant log line, through its adapter.
        unsafe { obs_source_create_internal_log_failed() }
    }
    fn destroy(&mut self) {
        // SAFETY: the new source, destroyed once; the core returns NULL
        // after it.
        unsafe { obs_source_create_internal_destroy(self.source) }
    }
}

/// `obs_source_t *obs_source_create_internal_entry(const char *id, const
/// char *name, const char *uuid, obs_data_t *settings, obs_data_t
/// *hotkey_data, bool private, uint32_t last_obs_ver, obs_canvas_t
/// *canvas)`.
///
/// # Safety
/// As the original: the arguments are those a public source constructor
/// passes (live data objects or NULL, C strings or NULL where libobs takes
/// them, a live canvas or NULL), with libobs started.
#[allow(clippy::too_many_arguments)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_source_create_internal_entry(
    id: *const c_char,
    name: *const c_char,
    uuid: *const c_char,
    settings: *mut c_void,
    hotkey_data: *mut c_void,
    private: bool,
    last_obs_ver: u32,
    canvas: *mut c_void,
) -> *mut c_void {
    let mut live = Live {
        id,
        name,
        uuid,
        settings,
        hotkey_data,
        last_obs_ver,
        source: ptr::null_mut(),
        info: ptr::null(),
    };
    if source_create_internal::create(&mut live, private, Canvas::from_raw(canvas)) {
        live.source
    } else {
        ptr::null_mut()
    }
}
