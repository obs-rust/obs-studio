//! Thin bridge for `obs_canvas_rename_source` (#6593): C owns the source and
//! canvas layouts, the canvas name table and the signal handlers, reached
//! through the private adapters of `obs-canvas-rename-source-fields.c.h`;
//! Rust orders the rename, the notifications and the cleanup.
use core::ffi::{c_char, c_void};
use core::ptr;
use std::ffi::CStr;

use obs_callback::ffi::calldata::{calldata, calldata_set_data};
use obs_util::ffi::bmem::bfree;

use crate::canvas_rename_source::{self, Host};
use crate::ffi::context_setname::{obs_context_data, obs_context_names, setname_in_locked_table};

unsafe extern "C" {
    fn obs_canvas_rename_source_canvas(source: *mut c_void) -> *mut c_void;
    fn obs_canvas_rename_source_set(
        source: *mut c_void,
        name: *const c_char,
        canvas: *mut c_void,
        names: *mut obs_context_names,
        setname: unsafe extern "C" fn(
            *mut obs_context_data,
            *const c_char,
            *mut c_void,
            *mut obs_context_names,
        ),
    ) -> bool;
    fn obs_canvas_rename_source_local(source: *mut c_void, data: *mut calldata);
    fn obs_canvas_rename_source_on_canvas(canvas: *mut c_void, data: *mut calldata);
    fn obs_canvas_rename_source_global(data: *mut calldata);
    fn obs_canvas_rename_source_release(canvas: *mut c_void);
}

/// A strong canvas reference taken from the source's weak one.
#[derive(Clone, Copy)]
struct Canvas(*mut c_void);

struct Source {
    source: *mut c_void,
    name: *const c_char,
}

/// `calldata_set_string`: a NULL string is stored as an empty entry.
///
/// # Safety
/// `data` is a live calldata and `value` is NULL or a live C string.
unsafe fn set_string(data: &mut calldata, name: &CStr, value: *const c_char) {
    // SAFETY: the caller keeps `value` live; calldata copies it.
    unsafe {
        if value.is_null() {
            calldata_set_data(data, name.as_ptr(), ptr::null(), 0);
        } else {
            let value = CStr::from_ptr(value);
            calldata_set_data(
                data,
                name.as_ptr(),
                value.as_ptr().cast(),
                value.to_bytes_with_nul().len(),
            );
        }
    }
}

impl Host for Source {
    type Canvas = Canvas;
    type Names = obs_context_names;
    type Data = calldata;

    fn canvas(&mut self) -> Option<Canvas> {
        // SAFETY: the ABI caller passes a live source.
        let canvas = unsafe { obs_canvas_rename_source_canvas(self.source) };
        (!canvas.is_null()).then_some(Canvas(canvas))
    }
    fn rename(&mut self, canvas: Canvas) -> Option<obs_context_names> {
        let mut names = obs_context_names::EMPTY;
        // SAFETY: the source, the requested name and the canvas reference are
        // live; the adapter calls `setname` with the canvas's table locked and
        // the source in it.
        let renamed = unsafe {
            obs_canvas_rename_source_set(
                self.source,
                self.name,
                canvas.0,
                &mut names,
                setname_in_locked_table,
            )
        };
        renamed.then_some(names)
    }
    fn data(&mut self, names: obs_context_names) -> calldata {
        let mut data = calldata {
            stack: ptr::null_mut(),
            size: 0,
            capacity: 0,
            fixed: false,
        };
        // SAFETY: the source is live, and its context keeps both names (or
        // NULL) until it is freed.
        unsafe {
            calldata_set_data(
                &mut data,
                c"source".as_ptr(),
                (&raw const self.source).cast(),
                size_of::<*mut c_void>(),
            );
            set_string(&mut data, c"new_name", names.new_name);
            set_string(&mut data, c"prev_name", names.prev_name);
        }
        data
    }
    fn signal_source(&mut self, data: &mut calldata) {
        // SAFETY: the source and the payload live through the synchronous callbacks.
        unsafe { obs_canvas_rename_source_local(self.source, data) }
    }
    fn signal_canvas(&mut self, canvas: Canvas, data: &mut calldata) {
        // SAFETY: this call holds the canvas reference; the payload is live.
        unsafe { obs_canvas_rename_source_on_canvas(canvas.0, data) }
    }
    fn flags(&self, canvas: Canvas) -> u32 {
        // SAFETY: this call holds the canvas reference.
        unsafe { super::canvas_flags_getter::obs_canvas_get_flags(canvas.0) }
    }
    fn signal_global(&mut self, data: &mut calldata) {
        // SAFETY: the core handler and the payload live through the callbacks.
        unsafe { obs_canvas_rename_source_global(data) }
    }
    fn free_data(&mut self, data: calldata) {
        if !data.fixed {
            // SAFETY: as calldata_free: release only a non-fixed libobs stack.
            unsafe { bfree(data.stack.cast()) }
        }
    }
    fn release(&mut self, canvas: Canvas) {
        // SAFETY: drops the reference `canvas()` took.
        unsafe { obs_canvas_rename_source_release(canvas.0) }
    }
}

/// The rename over the production adapters, what the export runs.
///
/// # Safety
/// `source` is a live source; when its canvas is alive, `name` is what
/// `obs_context_data_setname_ht` accepts.
pub unsafe fn rename_source_bridge(source: *mut c_void, name: *const c_char) {
    canvas_rename_source::rename_source(&mut Source { source, name });
}

/// `obs_canvas_rename_source` (hidden; `obs-internal.h`).
///
/// # Safety
/// As [`rename_source_bridge`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_canvas_rename_source(source: *mut c_void, name: *const c_char) {
    // SAFETY: the caller upholds the bridge's contract.
    unsafe { rename_source_bridge(source, name) }
}
