//! C ABI for `libobs/obs-module-free.c.h` (#6361).
//!
//! `free_module` is private (`obs-internal.h`): `obs_shutdown` and
//! `load_all_callback` call it inside libobs, so the shim stays hidden
//! (`libobs/cmake/rust-hidden.d`). The private `struct obs_module` layout,
//! the core's module list heads, the module's callbacks and its `bmalloc`
//! storage stay behind the thin C adapters in
//! `libobs/obs-module-free-fields.c.h`; Rust mirrors no C struct layout.

use core::ffi::{c_int, c_void};
use core::ptr::NonNull;

use crate::module_free::{self, List, ModuleFreeEnv, Path};

/// Opaque `struct obs_module`.
#[repr(C)]
#[allow(non_camel_case_types)]
pub struct obs_module {
    _private: [u8; 0],
}

unsafe extern "C" {
    fn obs_module_free_has_library(module: *const obs_module) -> bool;
    fn obs_module_free_has_free_locale(module: *const obs_module) -> bool;
    fn obs_module_free_call_free_locale(module: *mut obs_module);
    fn obs_module_free_loaded(module: *const obs_module) -> bool;
    fn obs_module_free_has_unload(module: *const obs_module) -> bool;
    fn obs_module_free_call_unload(module: *mut obs_module);
    fn obs_module_free_enabled(module: *const obs_module) -> bool;
    fn obs_module_free_first(enabled: bool) -> *mut obs_module;
    fn obs_module_free_set_first(enabled: bool, module: *mut obs_module);
    fn obs_module_free_next(module: *const obs_module) -> *mut obs_module;
    fn obs_module_free_set_next(module: *mut obs_module, next: *mut obs_module);
    fn obs_module_free_release_path(module: *mut obs_module, which: c_int);
    fn obs_module_free_release_list(module: *mut obs_module, which: c_int);
    fn obs_module_free_has_metadata(module: *const obs_module) -> bool;
    fn obs_module_free_release_metadata(module: *mut obs_module);
    fn obs_module_free_release(module: *mut obs_module);
}

fn raw(module: Option<NonNull<obs_module>>) -> *mut obs_module {
    module.map_or(core::ptr::null_mut(), NonNull::as_ptr)
}

struct Core;

// SAFETY (every method): `free_module`'s caller hands a live module, and the
// core and every module linked from its lists stay live for the call, as the
// C reads them; the module's callbacks are the module's own.
impl ModuleFreeEnv for Core {
    type Module = NonNull<obs_module>;

    fn has_library(&mut self, module: Self::Module) -> bool {
        unsafe { obs_module_free_has_library(module.as_ptr()) }
    }
    fn has_free_locale(&mut self, module: Self::Module) -> bool {
        unsafe { obs_module_free_has_free_locale(module.as_ptr()) }
    }
    fn free_locale(&mut self, module: Self::Module) {
        unsafe { obs_module_free_call_free_locale(module.as_ptr()) }
    }
    fn loaded(&mut self, module: Self::Module) -> bool {
        unsafe { obs_module_free_loaded(module.as_ptr()) }
    }
    fn has_unload(&mut self, module: Self::Module) -> bool {
        unsafe { obs_module_free_has_unload(module.as_ptr()) }
    }
    fn unload(&mut self, module: Self::Module) {
        unsafe { obs_module_free_call_unload(module.as_ptr()) }
    }
    fn enabled(&mut self, module: Self::Module) -> bool {
        unsafe { obs_module_free_enabled(module.as_ptr()) }
    }
    fn first(&mut self, enabled: bool) -> Option<Self::Module> {
        NonNull::new(unsafe { obs_module_free_first(enabled) })
    }
    fn set_first(&mut self, enabled: bool, module: Option<Self::Module>) {
        unsafe { obs_module_free_set_first(enabled, raw(module)) }
    }
    fn next(&mut self, module: Self::Module) -> Option<Self::Module> {
        NonNull::new(unsafe { obs_module_free_next(module.as_ptr()) })
    }
    fn set_next(&mut self, module: Self::Module, next: Option<Self::Module>) {
        unsafe { obs_module_free_set_next(module.as_ptr(), raw(next)) }
    }
    fn release_path(&mut self, module: Self::Module, path: Path) {
        unsafe { obs_module_free_release_path(module.as_ptr(), path as c_int) }
    }
    fn release_list(&mut self, module: Self::Module, list: List) {
        unsafe { obs_module_free_release_list(module.as_ptr(), list as c_int) }
    }
    fn has_metadata(&mut self, module: Self::Module) -> bool {
        unsafe { obs_module_free_has_metadata(module.as_ptr()) }
    }
    fn release_metadata(&mut self, module: Self::Module) {
        unsafe { obs_module_free_release_metadata(module.as_ptr()) }
    }
    fn release(&mut self, module: Self::Module) {
        unsafe { obs_module_free_release(module.as_ptr()) }
    }
}

/// Same contract as C `free_module`.
///
/// # Safety
/// `module` is NULL or a live module the caller owns, allocated with
/// `bmalloc` as libobs allocates modules; OBS is initialized, and every
/// module on the list the module belongs to is live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn free_module(module: *mut c_void) {
    module_free::free_module(&mut Core, NonNull::new(module.cast::<obs_module>()));
}
