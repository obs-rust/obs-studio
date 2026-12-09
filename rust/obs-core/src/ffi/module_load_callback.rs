//! C ABI for `libobs/obs-module-load-callback.c.h` (#6379).
//!
//! `load_all_callback` is private (`obs-internal.h`): the module loaders'
//! adapters hand it to module discovery inside libobs, so the shim stays
//! hidden (`libobs/cmake/rust-hidden.d`). `struct obs_module_info2`'s fields,
//! `obs` and its safe and disabled lists, `get_plugin_info`, the module
//! lookups and constructors, the private `struct obs_module` fields and
//! `struct fail_info` stay behind the thin C adapters in
//! `libobs/obs-module-load-callback-fields.c.h`; Rust mirrors no C struct
//! layout and logs through `blog()` itself.

use core::ffi::{c_char, c_int, c_void};
use core::marker::PhantomData;
use core::ptr::{self, NonNull};

use crate::module_load_callback::{self, LoadCallbackEnv, Log};

/// Opaque `struct obs_module_info2`.
#[repr(C)]
#[allow(non_camel_case_types)]
pub struct obs_module_info2 {
    _private: [u8; 0],
}

/// Opaque `struct obs_module`.
#[repr(C)]
#[allow(non_camel_case_types)]
pub struct obs_module {
    _private: [u8; 0],
}

/// `LOG_WARNING` and `LOG_DEBUG` in `util/base.h`.
const LOG_WARNING: c_int = 200;
const LOG_DEBUG: c_int = 400;

type Info = *const obs_module_info2;

unsafe extern "C" {
    fn obs_module_load_callback_type(info: Info) -> u32;
    fn obs_module_load_callback_name(info: Info) -> *const c_char;
    fn obs_module_load_callback_bin_path(info: Info) -> *const c_char;
    fn obs_module_load_callback_plugin_info(info: Info) -> bool;
    fn obs_module_load_callback_safe_count() -> usize;
    fn obs_module_load_callback_safe_listed(info: Info) -> bool;
    fn obs_module_load_callback_disabled_count() -> usize;
    fn obs_module_load_callback_disabled_listed(info: Info) -> bool;
    fn obs_module_load_callback_core_name(info: Info) -> bool;
    fn obs_module_load_callback_find(info: Info) -> *mut obs_module;
    fn obs_module_load_callback_module_bin_path(module: *const obs_module) -> *const c_char;
    fn obs_module_load_callback_disable(info: Info, state: u32) -> *mut obs_module;
    fn obs_module_load_callback_open(info: Info, module: *mut *mut obs_module) -> c_int;
    fn obs_module_load_callback_init(module: *mut obs_module) -> bool;
    fn obs_module_load_callback_free(module: *mut obs_module);
    fn obs_module_load_callback_set_type(module: *mut obs_module, info: Info);
    fn obs_module_load_callback_count_failure(param: *mut c_void, info: Info);
    fn blog(level: c_int, format: *const c_char, ...);
}

/// `blog()`'s type.
pub type Blog = unsafe extern "C" fn(level: c_int, format: *const c_char, ...);

/// The logger `load_all_callback` writes through, replaceable by the
/// oracle's recording one in Tier 3.
pub trait Calls {
    fn blog() -> Blog;
}

/// libobs's own `blog()`.
pub enum Libobs {}

impl Calls for Libobs {
    fn blog() -> Blog {
        blog
    }
}

fn raw(module: Option<NonNull<obs_module>>) -> *mut obs_module {
    module.map_or(ptr::null_mut(), NonNull::as_ptr)
}

struct Found<C> {
    param: *mut c_void,
    info: Info,
    calls: PhantomData<C>,
}

// SAFETY (every adapter call): module discovery hands a live `info` whose
// strings outlive the call, OBS is initialized while it walks the modules,
// `param` is NULL or the caller's `struct fail_info`, and every module passed
// back is one an adapter just returned.
impl<C: Calls> LoadCallbackEnv for Found<C> {
    type Module = NonNull<obs_module>;

    fn module_type(&mut self) -> u32 {
        unsafe { obs_module_load_callback_type(self.info) }
    }
    fn plugin_info(&mut self) -> bool {
        unsafe { obs_module_load_callback_plugin_info(self.info) }
    }
    fn safe_count(&mut self) -> usize {
        unsafe { obs_module_load_callback_safe_count() }
    }
    fn safe_listed(&mut self) -> bool {
        unsafe { obs_module_load_callback_safe_listed(self.info) }
    }
    fn disabled_count(&mut self) -> usize {
        unsafe { obs_module_load_callback_disabled_count() }
    }
    fn disabled_listed(&mut self) -> bool {
        unsafe { obs_module_load_callback_disabled_listed(self.info) }
    }
    fn core_name(&mut self) -> bool {
        unsafe { obs_module_load_callback_core_name(self.info) }
    }
    fn find_loaded(&mut self) -> Option<Self::Module> {
        NonNull::new(unsafe { obs_module_load_callback_find(self.info) })
    }
    fn log(&mut self, line: Log, existing: Option<Self::Module>) {
        let blog = C::blog();
        // SAFETY: static formats, each given the strings its conversions
        // name: the module's name and binary path and, for the already
        // loaded skips, the loaded module's binary path.
        unsafe {
            let name = obs_module_load_callback_name(self.info);
            let bin_path = obs_module_load_callback_bin_path(self.info);
            match line {
                Log::NotPlugin => blog(
                    LOG_WARNING,
                    c"Skipping module '%s', not an OBS plugin".as_ptr(),
                    bin_path,
                ),
                Log::NotSafe => blog(
                    LOG_WARNING,
                    c"Skipping module '%s', not on safe list".as_ptr(),
                    name,
                ),
                Log::Disabled => blog(
                    LOG_WARNING,
                    c"Skipping module '%s', is disabled".as_ptr(),
                    name,
                ),
                Log::LegacyCore => blog(
                    LOG_WARNING,
                    c"Skipping module '%s', is a legacy core module".as_ptr(),
                    name,
                ),
                Log::LoadedCore => blog(
                    LOG_DEBUG,
                    c"Skipping core module '%s' at '%s', already loaded".as_ptr(),
                    name,
                    bin_path,
                ),
                Log::LoadedLegacy => blog(
                    LOG_WARNING,
                    c"Skipping legacy plugin '%s' at '%s', already loaded from '%s'".as_ptr(),
                    name,
                    bin_path,
                    obs_module_load_callback_module_bin_path(raw(existing)),
                ),
                Log::LoadedPlugin => blog(
                    LOG_WARNING,
                    c"Skipping plugin '%s' at '%s', already loaded from '%s'".as_ptr(),
                    name,
                    bin_path,
                    obs_module_load_callback_module_bin_path(raw(existing)),
                ),
                Log::MissingExports => blog(
                    LOG_DEBUG,
                    c"Failed to load module file '%s', not an OBS plugin".as_ptr(),
                    bin_path,
                ),
                Log::FailedToOpen => blog(
                    LOG_DEBUG,
                    c"Failed to load module file '%s', module failed to open".as_ptr(),
                    bin_path,
                ),
                Log::Error => blog(
                    LOG_DEBUG,
                    c"Failed to load module file '%s' (unknown error)".as_ptr(),
                    bin_path,
                ),
                Log::IncompatibleVersion => blog(
                    LOG_DEBUG,
                    c"Failed to load module file '%s', incompatible version".as_ptr(),
                    bin_path,
                ),
                Log::CoreContinues => blog(
                    LOG_WARNING,
                    c"Core module '%s' could not be opened, continuing without it".as_ptr(),
                    name,
                ),
            }
        }
    }
    fn create_disabled(&mut self, state: u32) -> Option<Self::Module> {
        NonNull::new(unsafe { obs_module_load_callback_disable(self.info, state) })
    }
    fn open(&mut self) -> (i32, Option<Self::Module>) {
        let mut module = ptr::null_mut();
        let code = unsafe { obs_module_load_callback_open(self.info, &raw mut module) };
        (code, NonNull::new(module))
    }
    fn init(&mut self, module: Option<Self::Module>) -> bool {
        unsafe { obs_module_load_callback_init(raw(module)) }
    }
    fn free(&mut self, module: Option<Self::Module>) {
        unsafe { obs_module_load_callback_free(raw(module)) }
    }
    fn set_type(&mut self, module: Option<Self::Module>) {
        unsafe { obs_module_load_callback_set_type(raw(module), self.info) }
    }
    fn has_fail_info(&mut self) -> bool {
        !self.param.is_null()
    }
    fn count_failure(&mut self) {
        unsafe { obs_module_load_callback_count_failure(self.param, self.info) }
    }
}

/// Same contract as C `load_all_callback`, logging through `C::blog()`.
///
/// # Safety
/// As [`load_all_callback`].
pub unsafe fn load_all_callback_with<C: Calls>(param: *mut c_void, info: *const c_void) {
    if info.is_null() {
        return;
    }
    module_load_callback::load_all_callback(&mut Found::<C> {
        param,
        info: info.cast(),
        calls: PhantomData,
    });
}

/// Same contract as C `load_all_callback`.
///
/// # Safety
/// `param` is NULL or a live `struct fail_info *`; `info` is a live
/// `struct obs_module_info2 *` whose paths and name are NUL-terminated; OBS
/// is initialized.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn load_all_callback(param: *mut c_void, info: *const c_void) {
    // SAFETY: forwarded from the C ABI caller.
    unsafe { load_all_callback_with::<Libobs>(param, info) }
}
