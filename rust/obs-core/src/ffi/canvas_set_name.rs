//! Thin bridge: C owns canvas/context layouts; Rust orders the rename operations.
use core::ffi::{c_char, c_void};
use core::ptr;
use std::ffi::CStr;

use obs_callback::ffi::calldata::{calldata, calldata_set_data};
use obs_util::ffi::bmem::bfree;

use super::context_setname::obs_context_names;
use crate::canvas_set_name::{self, Host};

unsafe extern "C" {
    fn obs_canvas_rename_name(canvas: *mut c_void) -> *const c_char;
    fn obs_canvas_rename_private(canvas: *const c_void) -> bool;
    fn obs_canvas_rename_set_private(
        canvas: *mut c_void,
        name: *const c_char,
        names: *mut obs_context_names,
    );
    fn obs_canvas_rename_set_public(
        canvas: *mut c_void,
        name: *const c_char,
        names: *mut obs_context_names,
    );
    fn obs_canvas_rename_local(canvas: *mut c_void, data: *mut calldata);
    fn obs_canvas_rename_global(canvas: *mut c_void, data: *mut calldata);
}

struct Canvas {
    canvas: *mut c_void,
    name: *const c_char,
}

impl Host for Canvas {
    type Names = obs_context_names;
    type Data = calldata;

    fn requested(&self) -> Option<&[u8]> {
        if self.name.is_null() {
            None
        } else {
            // SAFETY: the ABI caller keeps the requested C string live for the call.
            Some(unsafe { CStr::from_ptr(self.name) }.to_bytes())
        }
    }
    fn flags(&self) -> u32 {
        // SAFETY: the ABI caller retains a live canvas.
        unsafe { super::canvas_flags_getter::obs_canvas_get_flags(self.canvas) }
    }
    fn current(&self) -> &[u8] {
        // SAFETY: the original strcmp requires a non-null context name; the
        // context keeps it until it is freed, also when another thread
        // renames the canvas.
        unsafe { CStr::from_ptr(obs_canvas_rename_name(self.canvas)) }.to_bytes()
    }
    fn private(&self) -> bool {
        // SAFETY: the ABI caller retains a live canvas, also across callbacks.
        unsafe { obs_canvas_rename_private(self.canvas) }
    }
    fn rename_private(&mut self) -> obs_context_names {
        let mut names = obs_context_names::EMPTY;
        // SAFETY: both pointers remain live; this is the original context setter.
        unsafe { obs_canvas_rename_set_private(self.canvas, self.name, &mut names) }
        names
    }
    fn rename_public(&mut self) -> obs_context_names {
        let mut names = obs_context_names::EMPTY;
        // SAFETY: both pointers remain live; C supplies the real name hash table.
        unsafe { obs_canvas_rename_set_public(self.canvas, self.name, &mut names) }
        names
    }
    fn data(&mut self, names: obs_context_names) -> calldata {
        let mut data = calldata {
            stack: ptr::null_mut(),
            size: 0,
            capacity: 0,
            fixed: false,
        };
        // SAFETY: the canvas is live. Its old name was non-null for the strcmp
        // and a nonempty request gives a non-null new one; the context keeps
        // both until it is freed.
        unsafe {
            calldata_set_data(
                &mut data,
                c"canvas".as_ptr(),
                (&raw const self.canvas).cast(),
                size_of::<*mut c_void>(),
            );
            let name = CStr::from_ptr(names.new_name);
            calldata_set_data(
                &mut data,
                c"new_name".as_ptr(),
                name.as_ptr().cast(),
                name.to_bytes_with_nul().len(),
            );
            let previous = CStr::from_ptr(names.prev_name);
            calldata_set_data(
                &mut data,
                c"prev_name".as_ptr(),
                previous.as_ptr().cast(),
                previous.to_bytes_with_nul().len(),
            );
        }
        data
    }
    fn signal_local(&mut self, data: &mut calldata) {
        // SAFETY: the canvas and mutable payload live through synchronous callbacks.
        unsafe { obs_canvas_rename_local(self.canvas, data) }
    }
    fn signal_global(&mut self, data: &mut calldata) {
        // SAFETY: the core signal handler and payload live through synchronous callbacks.
        unsafe { obs_canvas_rename_global(self.canvas, data) }
    }
    fn free_data(&mut self, data: calldata) {
        if !data.fixed {
            // SAFETY: as in calldata_free, release only a non-fixed libobs stack.
            unsafe { bfree(data.stack.cast()) }
        }
    }
}

/// # Safety
/// A nonempty name requires a live canvas; a non-main canvas must have a live,
/// non-null current name, as for the original C strcmp. The caller retains the
/// canvas through callbacks.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_canvas_set_name(canvas: *mut c_void, name: *const c_char) {
    canvas_set_name::set_name(&mut Canvas { canvas, name });
}
