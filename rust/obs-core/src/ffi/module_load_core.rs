//! C ABI for `libobs/obs-module-load-core.c.h` (#6356).
//!
//! `obs_load_core_modules` is public (`obs.h`). `obs->core_modules_loaded`,
//! the platform's `load_core_modules`, `load_all_callback` and the private
//! `struct fail_info` it fills stay in the thin C adapter
//! `libobs/obs-module-load-core-fields.c.h`.
//!
//! `find_core_module` is private: the platform core-module loaders
//! (`obs-core-modules-loader-{nix,win,mac}`) call it inside libobs, so the
//! shim stays hidden (`libobs/cmake/rust-hidden.d`). It reads and writes the
//! caller's `struct obs_runtime_module_info`, a public `obs.h` layout, and
//! calls the module-name shims (`obs_module_names_file_name`,
//! `obs_module_names_find_core`) as the C does.

use core::ffi::{c_char, c_int, c_void};
use core::marker::PhantomData;

use super::module_names::{obs_module_names_file_name, obs_module_names_find_core};
use super::module_paths::obs_find_module_callback2_t;
use crate::module_load_core::{self, CoreFinder, CoreLoader, ModuleInfo};

/// `struct obs_runtime_module_path` (`obs.h`).
#[repr(C)]
#[allow(non_camel_case_types)]
pub struct obs_runtime_module_path {
    pub binary: *const c_char,
    pub data: *const c_char,
}

/// `struct obs_runtime_module_info` (`obs.h`).
#[repr(C)]
#[allow(non_camel_case_types)]
pub struct obs_runtime_module_info {
    pub path_info: obs_runtime_module_path,
    /// `enum obs_runtime_module_type`.
    pub module_type: c_int,
    pub name: *const c_char,
}

/// `LOG_WARNING` in `util/base.h`.
const LOG_WARNING: c_int = 200;

unsafe extern "C" {
    fn obs_module_load_core_loaded() -> bool;
    fn obs_module_load_core_load_all() -> usize;
    fn obs_module_load_core_set_loaded(loaded: bool);
    fn obs_module_load_core_extension() -> *const c_char;
    fn blog(level: c_int, format: *const c_char, ...);
}

struct Core;

impl CoreLoader for Core {
    fn loaded(&mut self) -> bool {
        // SAFETY: the public API requires a live core, as the C reads it.
        unsafe { obs_module_load_core_loaded() }
    }
    fn load_all(&mut self) -> usize {
        // SAFETY: the adapter owns its stack failure accumulator for the
        // synchronous platform walk and releases it before returning.
        unsafe { obs_module_load_core_load_all() }
    }
    fn set_loaded(&mut self, loaded: bool) {
        // SAFETY: the same live core.
        unsafe { obs_module_load_core_set_loaded(loaded) }
    }
}

/// Same contract as C `obs_load_core_modules`.
///
/// # Safety
/// OBS must be initialized throughout the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_load_core_modules() -> bool {
    module_load_core::load_core_modules(&mut Core)
}

/// `blog()`'s type.
pub type Blog = unsafe extern "C" fn(level: c_int, format: *const c_char, ...);

/// The logger `find_core_module` warns through, replaceable by the oracle's
/// recording one in Tier 3.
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

struct Finder<C> {
    info: *mut obs_runtime_module_info,
    callback: obs_find_module_callback2_t,
    param: *mut c_void,
    calls: PhantomData<C>,
}

impl<C: Calls> CoreFinder for Finder<C> {
    type Text = *const c_char;
    fn file_name(&mut self, binary: *const c_char) -> *const c_char {
        // SAFETY: the caller's binary path is NULL or NUL-terminated.
        unsafe { obs_module_names_file_name(binary) }
    }
    fn set_name(&mut self, name: *const c_char) {
        // SAFETY: the caller's info is live and writable for the call.
        unsafe { (*self.info).name = name };
    }
    fn warn_not_core(&mut self, name: *const c_char) {
        // SAFETY: static format with one `%s`, given the module's name as the
        // C passes it.
        unsafe {
            C::blog()(
                LOG_WARNING,
                c"Module %s is not a core module, and must be loaded with the plugin loader."
                    .as_ptr(),
                name,
            )
        };
    }
    fn extension(&mut self) -> *const c_char {
        // SAFETY: the host returns a static NUL-terminated extension.
        unsafe { obs_module_load_core_extension() }
    }
    fn find(
        &mut self,
        binary: *const c_char,
        name: *const c_char,
        data: *const c_char,
        module_type: u32,
        ext: *const c_char,
    ) -> bool {
        // SAFETY: the caller's strings, callback and parameter, as the C
        // forwards them; the type is the caller's enum value unchanged.
        unsafe {
            obs_module_names_find_core(
                binary,
                name,
                data,
                module_type as c_int,
                ext,
                self.callback,
                self.param,
            )
        }
    }
}

/// Same contract as C `find_core_module`, warning through `C::blog()`.
///
/// # Safety
/// As [`find_core_module`].
pub unsafe fn find_core_module_with<C: Calls>(
    info: *mut obs_runtime_module_info,
    callback: obs_find_module_callback2_t,
    data: *mut c_void,
) -> bool {
    // SAFETY: the caller guarantees a live info.
    let module = unsafe {
        ModuleInfo {
            binary: (*info).path_info.binary,
            data: (*info).path_info.data,
            module_type: (*info).module_type as u32,
        }
    };
    module_load_core::find_core_module(
        &mut Finder::<C> {
            info,
            callback,
            param: data,
            calls: PhantomData,
        },
        module,
    )
}

/// Same contract as C `find_core_module`.
///
/// # Safety
/// `info` points to a live, writable `struct obs_runtime_module_info` whose
/// paths are NULL or NUL-terminated; `callback` is NULL or safe to call with
/// `data` during the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn find_core_module(
    info: *mut obs_runtime_module_info,
    callback: obs_find_module_callback2_t,
    data: *mut c_void,
) -> bool {
    // SAFETY: forwarded from the C ABI caller.
    unsafe { find_core_module_with::<Libobs>(info, callback, data) }
}
