//! C ABI bridge for `obs_load_plugins` (`libobs/obs-module-load-plugins.c.h`).
//!
//! All reads/writes of `struct obs_runtime_module_info`,
//! `struct obs_module_failure_info`, and private `struct fail_info` stay in the
//! thin C adapter `libobs/obs-module-load-plugins-fields.c.h` so no C struct
//! layout is duplicated in Rust.

use core::ffi::{c_char, c_int, c_void};

use crate::module_load_plugins::{Loader, SearchSpec, load_plugins};

type WithFailureBody = unsafe extern "C" fn(failure: *mut c_void, ctx: *mut c_void);

unsafe extern "C" {
    fn obs_module_load_plugins_info_binary(info: *const c_void) -> *const c_char;
    fn obs_module_load_plugins_info_data(info: *const c_void) -> *const c_char;
    fn obs_module_load_plugins_info_type(info: *const c_void) -> c_int;
    fn obs_module_load_plugins_extension() -> *const c_char;
    fn obs_module_load_plugins_with_failure(body: WithFailureBody, ctx: *mut c_void);
    fn obs_module_load_plugins_find(
        binary: *const c_char,
        data: *const c_char,
        module_type: c_int,
        ext: *const c_char,
        failure: *mut c_void,
    );
    fn obs_module_load_plugins_failure_count(failure: *const c_void) -> usize;
    fn obs_module_load_plugins_failure_modules(failure: *const c_void) -> *const c_char;
    fn obs_module_load_plugins_split_failed(
        modules: *const c_char,
        delimiter: c_char,
        include_empty: bool,
    ) -> *mut *mut c_char;
    fn obs_module_load_plugins_set_error_count(error: *mut c_void, count: usize);
    fn obs_module_load_plugins_set_error_failed_modules(
        error: *mut c_void,
        failed_modules: *mut *mut c_char,
    );
    fn obs_module_load_plugins_failure_free(failure: *mut c_void);
}

struct PluginLoader;

impl Loader for PluginLoader {
    type Info = *const c_void;
    type Error = *mut c_void;
    type Path = *const c_char;
    type Type = c_int;
    type Extension = *const c_char;
    type Failure = *mut c_void;
    type FailedText = *const c_char;
    type FailedList = *mut *mut c_char;

    fn with_failure<F: FnOnce(&mut Self, Self::Failure)>(&mut self, body: F) {
        struct State<'a, F> {
            host: &'a mut PluginLoader,
            body: Option<F>,
        }

        unsafe extern "C" fn trampoline<F>(failure: *mut c_void, ctx: *mut c_void)
        where
            F: FnOnce(&mut PluginLoader, *mut c_void),
        {
            // SAFETY: `ctx` points to the caller's live `State` for the
            // duration of this synchronous callback.
            let state = unsafe { &mut *ctx.cast::<State<'_, F>>() };
            if let Some(body) = state.body.take() {
                body(state.host, failure);
            }
        }

        let mut state = State {
            host: self,
            body: Some(body),
        };
        // SAFETY: `obs_module_load_plugins_with_failure` invokes `trampoline`
        // synchronously once with a zero-initialized stack `struct fail_info`.
        unsafe {
            obs_module_load_plugins_with_failure(trampoline::<F>, (&raw mut state).cast());
        }
    }

    fn read_info(&mut self, info: Self::Info) -> SearchSpec<Self::Path, Self::Type> {
        // SAFETY: `info` is a live `struct obs_runtime_module_info *` per the C
        // entry point's contract.
        unsafe {
            SearchSpec {
                binary: obs_module_load_plugins_info_binary(info),
                data: obs_module_load_plugins_info_data(info),
                module_type: obs_module_load_plugins_info_type(info),
            }
        }
    }

    fn module_extension(&mut self) -> Self::Extension {
        // SAFETY: host returns a static NUL-terminated extension string.
        unsafe { obs_module_load_plugins_extension() }
    }

    fn find_and_load(
        &mut self,
        spec: SearchSpec<Self::Path, Self::Type>,
        ext: Self::Extension,
        failure: Self::Failure,
    ) {
        // SAFETY: `spec`, `ext`, and the stack-scoped `failure` are live for
        // the synchronous discovery and loading walk.
        unsafe {
            obs_module_load_plugins_find(spec.binary, spec.data, spec.module_type, ext, failure);
        }
    }

    fn failure_count(&mut self, failure: Self::Failure) -> usize {
        // SAFETY: `failure` is the live scoped accumulator.
        unsafe { obs_module_load_plugins_failure_count(failure) }
    }

    fn set_error_count(&mut self, error: Self::Error, count: usize) {
        // SAFETY: `error` is a writable `struct obs_module_failure_info *`.
        unsafe {
            obs_module_load_plugins_set_error_count(error, count);
        }
    }

    fn failure_modules_text(&mut self, failure: Self::Failure) -> Self::FailedText {
        // SAFETY: `failure` is still live and not yet freed.
        unsafe { obs_module_load_plugins_failure_modules(failure) }
    }

    fn split_failed_modules(
        &mut self,
        text: Self::FailedText,
        delimiter: u8,
        include_empty: bool,
    ) -> Self::FailedList {
        // SAFETY: `text` is NULL or a live NUL-terminated dstr array.
        #[allow(clippy::unnecessary_cast)]
        unsafe {
            obs_module_load_plugins_split_failed(text, delimiter as c_char, include_empty)
        }
    }

    fn set_error_failed_modules(&mut self, error: Self::Error, list: Self::FailedList) {
        // SAFETY: `error` is a writable `struct obs_module_failure_info *`.
        unsafe {
            obs_module_load_plugins_set_error_failed_modules(error, list);
        }
    }

    fn free_failure_modules(&mut self, failure: Self::Failure) {
        // SAFETY: `failure` is the live scoped accumulator; released once after
        // `strlist_split`.
        unsafe {
            obs_module_load_plugins_failure_free(failure);
        }
    }
}

/// Bridge for `obs_load_plugins`, usable directly by Tier 3 parity tests.
///
/// # Safety
/// `info` must point to a readable `struct obs_runtime_module_info` and
/// `error` must point to a writable `struct obs_module_failure_info`, matching
/// the C `obs_load_plugins` contract.
pub unsafe fn load_plugins_bridge(info: *mut c_void, error: *mut c_void) {
    load_plugins(&mut PluginLoader, info.cast_const(), error);
}

/// # Safety
/// Same contract as C `obs_load_plugins`: `info` and `error` must be non-null
/// valid pointers and libobs must be initialized for module loading.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_load_plugins(info: *mut c_void, error: *mut c_void) {
    // SAFETY: forwarded from the C ABI caller.
    unsafe { load_plugins_bridge(info, error) };
}
