//! Thin bridge: `obs.c.h` owns `obs->procs` and the run routines already live
//! in obs-core. The calldata seam's decisions are
//! [`crate::source_profiler_procs`]; this module is the `calldata_t *`
//! plumbing and the registration `obs_init_handlers()` calls.
//!
//! `calldata` is the layout of `libobs/callback/calldata.h` from the
//! obs-callback crate, and the typed accessors are its Rust `calldata_get_data`
//! / `calldata_set_data` exports, which the C inline helpers call too. The
//! JSON the routines return is a `bmalloc` block released with `bfree` after
//! the copy, as in C.
//!
//! Intentional difference from C, where C dereferences a null pointer: a null
//! `calldata_t *` (or the null `data` procs are registered with) makes the
//! handler a no-op instead of faulting. The proc handler never calls one that
//! way.

use core::ffi::{CStr, c_char, c_void};
use core::ptr;

use obs_callback::ffi::calldata::{calldata, calldata_get_data, calldata_set_data};
use obs_callback::ffi::proc::proc_handler_add;
use obs_callback::proc::ProcHandler;
use obs_util::ffi::bmem::bfree;

use crate::ffi::source_profiler::{
    source_profiler_live_gpu_acquire, source_profiler_live_gpu_release,
    source_profiler_live_gpu_tree_json, source_profiler_run_results_json,
    source_profiler_run_start, source_profiler_run_status_json, source_profiler_run_stop,
};
use crate::source_profiler_procs::{
    self, API_PTR, GPU_OFFLOAD_GET_API_DECL, Host, LIVE_GPU_ACQUIRE_DECL, LIVE_GPU_RELEASE_DECL,
    LIVE_GPU_TREE_DECL, LiveHost, RUN_RESULTS_DECL, RUN_START_DECL, RUN_STATUS_DECL, RUN_STOP_DECL,
};

/// The real `calldata_t` and the routines it fronts.
struct Calldata;

impl Host for Calldata {
    type Data = calldata;
    type Json = *mut c_char;

    fn bool_in(&self, data: &calldata, name: &'static CStr) -> bool {
        let mut value = 0u8;
        // SAFETY: `data` is the live calldata of the call and `name` is
        // NUL-terminated. `value` is one writable byte, `sizeof(bool)`, which
        // is what `calldata_get_bool` reads; a refused member leaves it 0.
        let found = unsafe {
            calldata_get_data(
                data,
                name.as_ptr(),
                (&raw mut value).cast(),
                size_of::<u8>(),
            )
        };
        found && value != 0
    }

    fn int_in(&self, data: &calldata, name: &'static CStr) -> i64 {
        let mut value: i64 = 0;
        // SAFETY: as in `bool_in`, with `sizeof(long long)`.
        unsafe {
            calldata_get_data(
                data,
                name.as_ptr(),
                (&raw mut value).cast(),
                size_of::<i64>(),
            );
        }
        value
    }

    fn set_bool(&self, data: &mut calldata, name: &'static CStr, value: bool) {
        let byte = u8::from(value);
        // SAFETY: `data` is the live calldata of the call, writable, and
        // `name` is NUL-terminated. `sizeof(bool)` is one byte.
        unsafe {
            calldata_set_data(
                data,
                name.as_ptr(),
                (&raw const byte).cast(),
                size_of::<u8>(),
            )
        }
    }

    fn set_string(&self, data: &mut calldata, name: &'static CStr, value: &CStr) {
        let bytes = value.to_bytes_with_nul();
        // SAFETY: as in `set_bool`; the string lives through the copy, and
        // `calldata_set_string` stores the bytes with their NUL.
        unsafe { calldata_set_data(data, name.as_ptr(), bytes.as_ptr().cast(), bytes.len()) }
    }

    fn run_start(&self, gpu: bool, seconds: u32) -> bool {
        source_profiler_run_start(gpu, seconds)
    }

    fn run_stop(&self) {
        source_profiler_run_stop();
    }

    fn run_status_json(&self) -> *mut c_char {
        source_profiler_run_status_json()
    }

    fn run_results_json(&self) -> *mut c_char {
        source_profiler_run_results_json()
    }

    fn json<'a>(&self, json: &'a *mut c_char) -> &'a CStr {
        if json.is_null() {
            return c"";
        }
        // SAFETY: the routines return a NUL-terminated `bmalloc` block that is
        // still unreleased here.
        unsafe { CStr::from_ptr(*json) }
    }

    fn free_json(&self, json: *mut c_char) {
        // SAFETY: the block came from the routine and is released once.
        unsafe { bfree(json.cast()) }
    }
}

impl LiveHost for Calldata {
    type Data = calldata;
    type Json = *mut c_char;

    fn set_int(&self, data: &mut calldata, name: &'static CStr, value: i64) {
        // SAFETY: `data` is live and writable, `name` is NUL-terminated,
        // `sizeof(long long)` is 8 bytes (`calldata_set_int`).
        unsafe {
            calldata_set_data(
                data,
                name.as_ptr(),
                (&raw const value).cast(),
                size_of::<i64>(),
            )
        }
    }

    fn set_string(&self, data: &mut calldata, name: &'static CStr, value: &CStr) {
        <Self as Host>::set_string(self, data, name, value);
    }

    fn live_gpu_acquire(&self) -> usize {
        source_profiler_live_gpu_acquire()
    }

    fn live_gpu_release(&self) -> usize {
        source_profiler_live_gpu_release()
    }

    fn live_gpu_tree_json(&self) -> *mut c_char {
        source_profiler_live_gpu_tree_json()
    }

    fn json<'a>(&self, json: &'a *mut c_char) -> &'a CStr {
        <Self as Host>::json(self, json)
    }

    fn free_json(&self, json: *mut c_char) {
        <Self as Host>::free_json(self, json);
    }
}

/// # Safety
///
/// `cd` is null or the live calldata of the call.
unsafe fn data(cd: *mut c_void) -> Option<&'static mut calldata> {
    // SAFETY: the proc handler passes the calldata it is calling with.
    unsafe { cd.cast::<calldata>().as_mut() }
}

/// `proc_source_profiler_run_start`: what
/// [`source_profiler_procs::run_start`] decides, over the call's calldata.
///
/// # Safety
///
/// Called by the proc handler with the calldata of the call; `cd` is null or
/// live for the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn proc_source_profiler_run_start(_data: *mut c_void, cd: *mut c_void) {
    if let Some(cd) = unsafe { data(cd) } {
        source_profiler_procs::run_start(&Calldata, cd);
    }
}

/// `proc_source_profiler_run_stop`: the C ignores the calldata entirely.
///
/// # Safety
///
/// Same as [`proc_source_profiler_run_start`]; the calldata is unused.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn proc_source_profiler_run_stop(_data: *mut c_void, _cd: *mut c_void) {
    source_profiler_procs::run_stop(&Calldata);
}

/// `proc_source_profiler_run_status`: what
/// [`source_profiler_procs::run_status`] decides, over the call's calldata.
///
/// # Safety
///
/// Same as [`proc_source_profiler_run_start`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn proc_source_profiler_run_status(_data: *mut c_void, cd: *mut c_void) {
    if let Some(cd) = unsafe { data(cd) } {
        source_profiler_procs::run_status(&Calldata, cd);
    }
}

/// `proc_source_profiler_run_results`: what
/// [`source_profiler_procs::run_results`] decides, over the call's calldata.
///
/// # Safety
///
/// Same as [`proc_source_profiler_run_start`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn proc_source_profiler_run_results(_data: *mut c_void, cd: *mut c_void) {
    if let Some(cd) = unsafe { data(cd) } {
        source_profiler_procs::run_results(&Calldata, cd);
    }
}

/// `proc_source_profiler_live_gpu_acquire` (#6900).
///
/// # Safety
///
/// Same as [`proc_source_profiler_run_start`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn proc_source_profiler_live_gpu_acquire(
    _data: *mut c_void,
    cd: *mut c_void,
) {
    if let Some(cd) = unsafe { data(cd) } {
        source_profiler_procs::live_gpu_acquire(&Calldata, cd);
    }
}

/// `proc_source_profiler_live_gpu_release` (#6900).
///
/// # Safety
///
/// Same as [`proc_source_profiler_run_start`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn proc_source_profiler_live_gpu_release(
    _data: *mut c_void,
    cd: *mut c_void,
) {
    if let Some(cd) = unsafe { data(cd) } {
        source_profiler_procs::live_gpu_release(&Calldata, cd);
    }
}

/// `proc_source_profiler_live_gpu_tree` (#6900).
///
/// # Safety
///
/// Same as [`proc_source_profiler_run_start`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn proc_source_profiler_live_gpu_tree(_data: *mut c_void, cd: *mut c_void) {
    if let Some(cd) = unsafe { data(cd) } {
        source_profiler_procs::live_gpu_tree(&Calldata, cd);
    }
}

/// `proc_gpu_offload_get_api` (#6894): hands plugins a static pointer to the
/// `obs_gpu_offload_api` vtable so encoder plugins can run offload sessions
/// without adding exported symbols to `libobs`.
///
/// # Safety
///
/// Same as [`proc_source_profiler_run_start`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn proc_gpu_offload_get_api(_data: *mut c_void, cd: *mut c_void) {
    if let Some(cd) = unsafe { data(cd) } {
        let ptr_val: *const c_void = obs_gpu_offload::ffi::obs_gpu_offload_api_table().cast();
        // SAFETY: `cd` is valid calldata and `API_PTR` is NUL-terminated;
        // `calldata_set_ptr` stores `sizeof(void *)` bytes of the pointer value.
        unsafe {
            calldata_set_data(
                cd,
                API_PTR.as_ptr(),
                (&raw const ptr_val).cast(),
                size_of::<*const c_void>(),
            );
        }
    }
}

/// `add_source_profiler_procs`: the four `proc_handler_add` calls
/// `obs_init_handlers()` makes, in the C's order, each with a null `data`.
///
/// # Safety
///
/// `procs` is the handler `obs_init_handlers()` just created; the calls store
/// the four callbacks in it.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn add_source_profiler_procs(procs: *mut ProcHandler) {
    // SAFETY: the caller passes the live handler; the declaration strings are
    // static and NUL-terminated, and `proc_handler_add` copies what it keeps.
    unsafe {
        proc_handler_add(
            procs,
            RUN_START_DECL.as_ptr(),
            Some(proc_source_profiler_run_start),
            ptr::null_mut(),
        );
        proc_handler_add(
            procs,
            RUN_STOP_DECL.as_ptr(),
            Some(proc_source_profiler_run_stop),
            ptr::null_mut(),
        );
        proc_handler_add(
            procs,
            RUN_STATUS_DECL.as_ptr(),
            Some(proc_source_profiler_run_status),
            ptr::null_mut(),
        );
        proc_handler_add(
            procs,
            RUN_RESULTS_DECL.as_ptr(),
            Some(proc_source_profiler_run_results),
            ptr::null_mut(),
        );
        proc_handler_add(
            procs,
            LIVE_GPU_ACQUIRE_DECL.as_ptr(),
            Some(proc_source_profiler_live_gpu_acquire),
            ptr::null_mut(),
        );
        proc_handler_add(
            procs,
            LIVE_GPU_RELEASE_DECL.as_ptr(),
            Some(proc_source_profiler_live_gpu_release),
            ptr::null_mut(),
        );
        proc_handler_add(
            procs,
            LIVE_GPU_TREE_DECL.as_ptr(),
            Some(proc_source_profiler_live_gpu_tree),
            ptr::null_mut(),
        );
        proc_handler_add(
            procs,
            GPU_OFFLOAD_GET_API_DECL.as_ptr(),
            Some(proc_gpu_offload_get_api),
            ptr::null_mut(),
        );
    }
}
