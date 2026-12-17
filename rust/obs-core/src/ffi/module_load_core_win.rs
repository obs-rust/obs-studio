#![cfg(windows)]
//! C ABI for `libobs/obs-core-modules-loader-win.c.h` (#7073).
//!
//! The Windows `load_core_modules` is private: `obs-module-load-core.c.h`
//! calls it inside libobs, so the shim stays hidden
//! (`libobs/cmake/rust-hidden.d`). The steps it takes - the two templates,
//! `os_get_abs_path_ptr`, the dstr operations, the `obs_core_modules` table,
//! `find_core_module` and the error log - stay in the C adapter
//! `libobs/obs-core-modules-loader-win-adapter.c.h`; this file is the host
//! that calls them in the reference's order.

use core::ffi::{c_char, c_uint, c_void};
use core::ptr::null_mut;

use obs_util::ffi::dstr::dstr;

use super::module_paths::obs_find_module_callback2_t;
use crate::module_load_core_win::{self, Host};

unsafe extern "C" {
    fn core_module_loader_bin() -> *const c_char;
    fn core_module_loader_data() -> *const c_char;
    fn core_module_loader_abs_path(path: *const c_char) -> *mut c_char;
    fn core_module_loader_init_copy(path: *mut dstr, source: *const c_char);
    fn core_module_loader_replace_module(path: *mut dstr, name: *const c_char);
    fn core_module_loader_forward_slashes(path: *mut dstr);
    fn core_module_loader_free_path(path: *mut dstr);
    fn core_module_loader_free_abs_path(path: *mut c_char);
    fn core_module_loader_count() -> c_uint;
    fn core_module_loader_name(index: c_uint) -> *const c_char;
    fn core_module_loader_find(
        binary: *const c_char,
        data_path: *const c_char,
        name: *const c_char,
        callback: obs_find_module_callback2_t,
        param: *mut c_void,
    ) -> bool;
    fn core_module_loader_log_failed(name: *const c_char);
}

/// The adapter's steps over the real libobs state.
struct Adapter {
    callback: obs_find_module_callback2_t,
    data: *mut c_void,
}

impl Host for Adapter {
    type Template = *const c_char;
    type AbsPath = *mut c_char;
    type Path = *mut dstr;
    type Name = *const c_char;

    fn bin_template(&self) -> *const c_char {
        // SAFETY: a static path template held by the adapter.
        unsafe { core_module_loader_bin() }
    }

    fn data_template(&self) -> *const c_char {
        // SAFETY: a static path template held by the adapter.
        unsafe { core_module_loader_data() }
    }

    fn abs_path(&mut self, template: *const c_char) -> *mut c_char {
        // SAFETY: `template` is the adapter's NUL-terminated template; the
        // result is `bmalloc`'d for `free_abs_path`.
        unsafe { core_module_loader_abs_path(template) }
    }

    fn init_copy(&mut self, source: *mut c_char) -> *mut dstr {
        let path = Box::into_raw(Box::new(dstr {
            array: null_mut(),
            len: 0,
            capacity: 0,
        }));
        // SAFETY: `path` is a fresh `struct dstr` and `source` is a live
        // NUL-terminated absolute path; `dstr_init_copy` allocates a copy
        // that `free_path` releases.
        unsafe { core_module_loader_init_copy(path, source) };
        path
    }

    fn replace_module(&mut self, path: *mut dstr, name: *const c_char) {
        // SAFETY: `path` is the walk's live copy and `name` is the table
        // entry being loaded.
        unsafe { core_module_loader_replace_module(path, name) };
    }

    fn forward_slashes(&mut self, path: *mut dstr) {
        // SAFETY: the same live copy.
        unsafe { core_module_loader_forward_slashes(path) };
    }

    fn free_path(&mut self, path: *mut dstr) {
        // SAFETY: `path` was returned by `init_copy` and is released once;
        // the box holding the struct is then reclaimed.
        unsafe {
            core_module_loader_free_path(path);
            drop(Box::from_raw(path));
        }
    }

    fn module_count(&mut self) -> usize {
        // SAFETY: the generated table count, read only.
        unsafe { core_module_loader_count() as usize }
    }

    fn module_name(&mut self, index: usize) -> *const c_char {
        // SAFETY: the walk only asks for indexes below the count.
        unsafe { core_module_loader_name(index as c_uint) }
    }

    fn find(&mut self, binary: *mut dstr, data: *mut dstr, name: *const c_char) -> bool {
        // SAFETY: both paths are live for the call; the adapter builds the
        // `struct obs_runtime_module_info` from their arrays, as the C did.
        unsafe {
            core_module_loader_find(
                (*binary).array,
                (*data).array,
                name,
                self.callback,
                self.data,
            )
        }
    }

    fn log_failed(&mut self, name: *const c_char) {
        // SAFETY: the same table entry, NUL-terminated.
        unsafe { core_module_loader_log_failed(name) };
    }

    fn free_abs_path(&mut self, path: *mut c_char) {
        // SAFETY: the walk's own absolute path from `abs_path`, released
        // once.
        unsafe { core_module_loader_free_abs_path(path) };
    }
}

/// Same contract as C `load_core_modules`.
///
/// # Safety
/// `callback` and `data` are the caller's, passed to `find_core_module` for
/// every module; OBS must be initialized throughout the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn load_core_modules(
    callback: obs_find_module_callback2_t,
    data: *mut c_void,
) {
    let mut host = Adapter { callback, data };
    module_load_core_win::load_core_modules(&mut host);
}
