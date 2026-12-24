//! C ABI for `libobs/obs-context-setup.c.h` (#6406).
//!
//! The three functions are private (`obs-internal.h`): every source, output,
//! encoder, service and canvas create and destroy path calls them inside
//! libobs, so the shims stay hidden (`libobs/cmake/rust-hidden.d`). The
//! private `struct obs_context_data` fields, the zeroing, the mutex calls,
//! the handlers, the UUID copy and generation, `dup_name()`, the `obs_data`
//! references, the hotkey release, the list removal and the frees stay behind the thin C adapters in
//! `libobs/obs-context-setup-fields.c.h`; Rust mirrors no C struct layout
//! and never reads a name, UUID or settings object.

use core::ffi::{c_char, c_void};
use core::ptr::NonNull;

use crate::context_setup::{self, ObjType, Setup, SetupHost};
use crate::ffi::control_block::ControlBlock;

/// Opaque `struct obs_context_data`.
#[repr(C)]
#[allow(non_camel_case_types)]
pub struct obs_context_data {
    _private: [u8; 0],
}

/// Opaque `obs_data_t`.
#[repr(C)]
#[allow(non_camel_case_types)]
pub struct obs_data_t {
    _private: [u8; 0],
}

/// `obs_destroy_cb`.
#[allow(non_camel_case_types)]
pub type obs_destroy_cb = Option<unsafe extern "C" fn(*mut c_void)>;

type Context = *mut obs_context_data;

unsafe extern "C" {
    fn obs_context_setup_reset(context: Context, kind: ObjType, private: bool);
    fn obs_context_setup_init_rename_mutex(context: Context) -> bool;
    fn obs_context_setup_create_signals(context: Context) -> bool;
    fn obs_context_setup_create_procs(context: Context) -> bool;
    fn obs_context_setup_uuid_is_full(uuid: *const c_char) -> bool;
    fn obs_context_setup_copy_uuid(context: Context, uuid: *const c_char);
    fn obs_context_setup_generate_uuid(context: Context);
    fn obs_context_setup_assign_name(context: Context, name: *const c_char);
    fn obs_context_setup_take_settings(context: Context, settings: *mut obs_data_t);
    fn obs_context_setup_take_hotkey_data(context: Context, hotkey_data: *mut obs_data_t);
    fn obs_context_setup_release_hotkeys(context: Context);
    fn obs_context_setup_destroy_signals(context: Context);
    fn obs_context_setup_destroy_procs(context: Context);
    fn obs_context_setup_release_settings(context: Context);
    fn obs_context_setup_remove(context: Context);
    fn obs_context_setup_destroy_rename_mutex(context: Context);
    fn obs_context_setup_free_name(context: Context);
    fn obs_context_setup_free_uuid(context: Context);
    fn obs_context_setup_cached_names(context: *const obs_context_data) -> usize;
    fn obs_context_setup_free_cached_name(context: Context, index: usize);
    fn obs_context_setup_free_rename_cache(context: Context);
    fn obs_context_setup_clear(context: Context);
    fn obs_context_setup_set_control(context: Context, control: *mut ControlBlock);
    fn obs_context_setup_set_destroy(context: Context, destroy: obs_destroy_cb);
}

/// The live C context. Every handle is the caller's own: a non-null
/// context, or the name, UUID, settings, hotkey data, object and destroy
/// callback it passed, handed to the adapters as given.
struct Live;

fn ptr<T>(value: Option<NonNull<T>>) -> *mut T {
    value.map_or(core::ptr::null_mut(), NonNull::as_ptr)
}

// SAFETY (every call below): the shims' callers pass a context they own
// (zeroed or initialized by `obs_context_data_init`, as each step expects),
// a NUL-terminated name and UUID or NULL, and settings and hotkey data that
// are live `obs_data_t` or NULL (the C's own contract). The adapters touch
// only that context and the objects it holds.
impl SetupHost for Live {
    type Context = NonNull<obs_context_data>;
    type Uuid = NonNull<c_char>;
    type Name = NonNull<c_char>;
    type Data = NonNull<obs_data_t>;
    type Object = *mut c_void;
    type Destroy = obs_destroy_cb;

    fn reset(&mut self, context: Self::Context, kind: ObjType, private: bool) {
        unsafe { obs_context_setup_reset(context.as_ptr(), kind, private) }
    }
    fn init_rename_mutex(&mut self, context: Self::Context) -> bool {
        unsafe { obs_context_setup_init_rename_mutex(context.as_ptr()) }
    }
    fn create_signals(&mut self, context: Self::Context) -> bool {
        unsafe { obs_context_setup_create_signals(context.as_ptr()) }
    }
    fn create_procs(&mut self, context: Self::Context) -> bool {
        unsafe { obs_context_setup_create_procs(context.as_ptr()) }
    }
    fn uuid_is_full(&mut self, uuid: Self::Uuid) -> bool {
        unsafe { obs_context_setup_uuid_is_full(uuid.as_ptr()) }
    }
    fn copy_uuid(&mut self, context: Self::Context, uuid: Self::Uuid) {
        unsafe { obs_context_setup_copy_uuid(context.as_ptr(), uuid.as_ptr()) }
    }
    fn generate_uuid(&mut self, context: Self::Context) {
        unsafe { obs_context_setup_generate_uuid(context.as_ptr()) }
    }
    fn assign_name(&mut self, context: Self::Context, name: Option<Self::Name>) {
        unsafe { obs_context_setup_assign_name(context.as_ptr(), ptr(name)) }
    }
    fn take_settings(&mut self, context: Self::Context, settings: Option<Self::Data>) {
        unsafe { obs_context_setup_take_settings(context.as_ptr(), ptr(settings)) }
    }
    fn take_hotkey_data(&mut self, context: Self::Context, hotkey_data: Option<Self::Data>) {
        unsafe { obs_context_setup_take_hotkey_data(context.as_ptr(), ptr(hotkey_data)) }
    }
    fn release_hotkeys(&mut self, context: Self::Context) {
        unsafe { obs_context_setup_release_hotkeys(context.as_ptr()) }
    }
    fn destroy_signals(&mut self, context: Self::Context) {
        unsafe { obs_context_setup_destroy_signals(context.as_ptr()) }
    }
    fn destroy_procs(&mut self, context: Self::Context) {
        unsafe { obs_context_setup_destroy_procs(context.as_ptr()) }
    }
    fn release_settings(&mut self, context: Self::Context) {
        unsafe { obs_context_setup_release_settings(context.as_ptr()) }
    }
    fn remove(&mut self, context: Self::Context) {
        unsafe { obs_context_setup_remove(context.as_ptr()) }
    }
    fn destroy_rename_mutex(&mut self, context: Self::Context) {
        unsafe { obs_context_setup_destroy_rename_mutex(context.as_ptr()) }
    }
    fn free_name(&mut self, context: Self::Context) {
        unsafe { obs_context_setup_free_name(context.as_ptr()) }
    }
    fn free_uuid(&mut self, context: Self::Context) {
        unsafe { obs_context_setup_free_uuid(context.as_ptr()) }
    }
    fn cached_names(&mut self, context: Self::Context) -> usize {
        unsafe { obs_context_setup_cached_names(context.as_ptr()) }
    }
    fn free_cached_name(&mut self, context: Self::Context, index: usize) {
        unsafe { obs_context_setup_free_cached_name(context.as_ptr(), index) }
    }
    fn free_rename_cache(&mut self, context: Self::Context) {
        unsafe { obs_context_setup_free_rename_cache(context.as_ptr()) }
    }
    fn clear(&mut self, context: Self::Context) {
        unsafe { obs_context_setup_clear(context.as_ptr()) }
    }
    fn create_control(&mut self, context: Self::Context, object: Self::Object) {
        unsafe { obs_context_setup_set_control(context.as_ptr(), ControlBlock::allocate(object)) }
    }
    fn set_destroy(&mut self, context: Self::Context, destroy: Self::Destroy) {
        unsafe { obs_context_setup_set_destroy(context.as_ptr(), destroy) }
    }
}

fn context(context: Context, function: &str) -> NonNull<obs_context_data> {
    // The C dereferences it (`init` asserts, then zeroes it).
    NonNull::new(context).unwrap_or_else(|| panic!("{function}: NULL context"))
}

/// Same contract as C `obs_context_data_init`: zero `context`, create its
/// rename-cache mutex, signal and proc handlers, take or generate its UUID,
/// name it and take references on `settings` and `hotkey_data`; on a failed
/// step, free what was made and return `false`.
///
/// # Safety
///
/// `context` is writable storage for a `struct obs_context_data`; `name`
/// and `uuid` are NULL or NUL-terminated; `settings` and `hotkey_data` are
/// NULL or live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_context_data_init(
    context_ptr: Context,
    kind: ObjType,
    settings: *mut obs_data_t,
    name: *const c_char,
    uuid: *const c_char,
    hotkey_data: *mut obs_data_t,
    private: bool,
) -> bool {
    let context = context(context_ptr, "obs_context_data_init");
    let setup = Setup::<Live> {
        kind,
        settings: NonNull::new(settings),
        name: NonNull::new(name.cast_mut()),
        uuid: NonNull::new(uuid.cast_mut()),
        hotkey_data: NonNull::new(hotkey_data),
        private,
    };
    context_setup::init(&mut Live, context, &setup)
}

/// Same contract as C `obs_context_data_free`: release the hotkeys,
/// handlers and settings, take the context out of its list, destroy its
/// mutex, free its name, UUID and rename cache, then zero it.
///
/// # Safety
///
/// `context` was set up by `obs_context_data_init` (or zeroed) and is not
/// used by another thread.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_context_data_free(context_ptr: Context) {
    context_setup::free(&mut Live, context(context_ptr, "obs_context_data_free"));
}

/// Same contract as C `obs_context_init_control`: give `context` a new
/// weak-reference control block pointing at `object`, and `destroy`.
///
/// # Safety
///
/// `context` is a live context of `object`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_context_init_control(
    context_ptr: Context,
    object: *mut c_void,
    destroy: obs_destroy_cb,
) {
    context_setup::init_control(
        &mut Live,
        context(context_ptr, "obs_context_init_control"),
        object,
        destroy,
    );
}
