//! `obs_output_create()` (public, #6268) over the live adapter
//! `libobs/obs-output-create-fields.c.h`, which keeps the type lookup, the
//! allocation, every mutex and event, the context, the logs, the info copy,
//! the core media, the defaults, the control block, the serial, the list,
//! the plugin's create and the failure path's destroy in C.
use crate::output_create::{Create, Mutex, create};
use ::core::ffi::{c_char, c_void};
use ::core::ptr;

unsafe extern "C" {
    fn obs_output_create_entry_find(id: *const c_char) -> *const c_void;
    fn obs_output_create_entry_alloc() -> *mut c_void;
    fn obs_output_create_entry_init_mutex(output: *mut c_void, which: u32) -> bool;
    fn obs_output_create_entry_init_stopping_event(output: *mut c_void) -> bool;
    fn obs_output_create_entry_init_context(
        output: *mut c_void,
        name: *const c_char,
        settings: *mut c_void,
        hotkey_data: *mut c_void,
    ) -> bool;
    fn obs_output_create_entry_add_signals(output: *mut c_void);
    fn obs_output_create_entry_signal_stopping(output: *mut c_void);
    fn obs_output_create_entry_log_not_found(id: *const c_char);
    fn obs_output_create_entry_own_id(output: *mut c_void, id: *const c_char);
    fn obs_output_create_entry_copy_info(output: *mut c_void, info: *const c_void);
    fn obs_output_create_entry_set_owner(output: *mut c_void, info: *const c_void);
    fn obs_output_create_entry_encoded(output: *const c_void) -> bool;
    fn obs_output_create_entry_use_core_video(output: *mut c_void);
    fn obs_output_create_entry_use_core_audio(output: *mut c_void);
    fn obs_output_create_entry_has_get_defaults(output: *const c_void) -> bool;
    fn obs_output_create_entry_get_defaults(output: *mut c_void);
    fn obs_output_create_entry_init_reconnect_event(output: *mut c_void) -> bool;
    fn obs_output_create_entry_set_reconnect_defaults(output: *mut c_void);
    fn obs_output_create_entry_set_valid(output: *mut c_void);
    fn obs_output_create_entry_init_control(output: *mut c_void);
    fn obs_output_create_entry_assign_serial(output: *mut c_void);
    fn obs_output_create_entry_insert(output: *mut c_void);
    fn obs_output_create_entry_plugin_create(output: *mut c_void, info: *const c_void);
    fn obs_output_create_entry_has_data(output: *const c_void) -> bool;
    fn obs_output_create_entry_log_create_failed(name: *const c_char);
    fn obs_output_create_entry_log_created(name: *const c_char, id: *const c_char);
    fn obs_output_create_entry_destroy(output: *mut c_void);
}

/// The caller's arguments, the type the lookup found and the output being
/// built.
struct Live {
    id: *const c_char,
    name: *const c_char,
    settings: *mut c_void,
    hotkey_data: *mut c_void,
    info: *const c_void,
    output: *mut c_void,
}

// SAFETY (every method below): the core calls `find_info()` first, then
// `alloc()`, so every entry that takes the output gets the live output
// `bzalloc()` returned (which aborts rather than return NULL), and none runs
// after `destroy()`, after which the core returns. The info entries run only
// when `find_info()` found the type, so `info` is its registered,
// never-freed `obs_output_info`. The id, name, settings and hotkey data are
// the caller's, passed on exactly as the C passes them.
impl Create for Live {
    fn find_info(&mut self) -> bool {
        // SAFETY: see the impl; find_output() takes the caller's id.
        self.info = unsafe { obs_output_create_entry_find(self.id) };
        !self.info.is_null()
    }
    fn alloc(&mut self) {
        // SAFETY: allocates and initializes the mutex values only.
        self.output = unsafe { obs_output_create_entry_alloc() };
        // SAFETY: the output is new and zeroed.
        unsafe { super::output_threads::create(self.output) };
    }
    fn init_mutex(&mut self, mutex: Mutex) -> bool {
        // SAFETY: see the impl.
        unsafe { obs_output_create_entry_init_mutex(self.output, mutex.index()) }
    }
    fn init_stopping_event(&mut self) -> bool {
        // SAFETY: see the impl.
        unsafe { obs_output_create_entry_init_stopping_event(self.output) }
    }
    fn init_context(&mut self) -> bool {
        // SAFETY: see the impl.
        unsafe {
            obs_output_create_entry_init_context(
                self.output,
                self.name,
                self.settings,
                self.hotkey_data,
            )
        }
    }
    fn add_signals(&mut self) {
        // SAFETY: see the impl; init_context() made the signal handler.
        unsafe { obs_output_create_entry_add_signals(self.output) }
    }
    fn signal_stopping(&mut self) {
        // SAFETY: see the impl; init_stopping_event() made the event.
        unsafe { obs_output_create_entry_signal_stopping(self.output) }
    }
    fn log_not_found(&mut self) {
        // SAFETY: see the impl.
        unsafe { obs_output_create_entry_log_not_found(self.id) }
    }
    fn own_id(&mut self) {
        // SAFETY: see the impl.
        unsafe { obs_output_create_entry_own_id(self.output, self.id) }
    }
    fn copy_info(&mut self) {
        // SAFETY: see the impl; only for a registered type.
        unsafe { obs_output_create_entry_copy_info(self.output, self.info) }
    }
    fn set_owner(&mut self) {
        // SAFETY: see the impl; only for a registered type.
        unsafe { obs_output_create_entry_set_owner(self.output, self.info) }
    }
    fn encoded(&mut self) -> bool {
        // SAFETY: see the impl.
        unsafe { obs_output_create_entry_encoded(self.output) }
    }
    fn use_core_video(&mut self) {
        // SAFETY: see the impl.
        unsafe { obs_output_create_entry_use_core_video(self.output) }
    }
    fn use_core_audio(&mut self) {
        // SAFETY: see the impl.
        unsafe { obs_output_create_entry_use_core_audio(self.output) }
    }
    fn has_get_defaults(&mut self) -> bool {
        // SAFETY: see the impl.
        unsafe { obs_output_create_entry_has_get_defaults(self.output) }
    }
    fn get_defaults(&mut self) {
        // SAFETY: see the impl; has_get_defaults() found the callback and
        // init_context() made the settings.
        unsafe { obs_output_create_entry_get_defaults(self.output) }
    }
    fn init_reconnect_event(&mut self) -> bool {
        // SAFETY: see the impl.
        unsafe { obs_output_create_entry_init_reconnect_event(self.output) }
    }
    fn set_reconnect_defaults(&mut self) {
        // SAFETY: see the impl.
        unsafe { obs_output_create_entry_set_reconnect_defaults(self.output) }
    }
    fn set_valid(&mut self) {
        // SAFETY: see the impl.
        unsafe { obs_output_create_entry_set_valid(self.output) }
    }
    fn init_control(&mut self) {
        // SAFETY: see the impl.
        unsafe { obs_output_create_entry_init_control(self.output) }
    }
    fn assign_serial(&mut self) {
        // SAFETY: see the impl.
        unsafe { obs_output_create_entry_assign_serial(self.output) }
    }
    fn insert(&mut self) {
        // SAFETY: see the impl; the context is initialized and the core
        // inserts the output once.
        unsafe { obs_output_create_entry_insert(self.output) }
    }
    fn plugin_create(&mut self) {
        // SAFETY: see the impl; only for a registered type, whose create
        // the registration requires.
        unsafe { obs_output_create_entry_plugin_create(self.output, self.info) }
    }
    fn has_data(&mut self) -> bool {
        // SAFETY: see the impl.
        unsafe { obs_output_create_entry_has_data(self.output) }
    }
    fn log_create_failed(&mut self) {
        // SAFETY: see the impl.
        unsafe { obs_output_create_entry_log_create_failed(self.name) }
    }
    fn log_created(&mut self) {
        // SAFETY: see the impl.
        unsafe { obs_output_create_entry_log_created(self.name, self.id) }
    }
    fn destroy(&mut self) {
        // SAFETY: see the impl; the core returns NULL right after, so the
        // pointer is never used again.
        unsafe { obs_output_create_entry_destroy(self.output) }
    }
}

/// `obs_output_t *obs_output_create(const char *id, const char *name,
/// obs_data_t *settings, obs_data_t *hotkey_data)`.
///
/// # Safety
/// The arguments are what the C requires: an id and name valid for the
/// call, and settings and hotkey data that are NULL or live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_output_create(
    id: *const c_char,
    name: *const c_char,
    settings: *mut c_void,
    hotkey_data: *mut c_void,
) -> *mut c_void {
    let mut live = Live {
        id,
        name,
        settings,
        hotkey_data,
        info: ptr::null(),
        output: ptr::null_mut(),
    };
    if create(&mut live) {
        live.output
    } else {
        ptr::null_mut()
    }
}
