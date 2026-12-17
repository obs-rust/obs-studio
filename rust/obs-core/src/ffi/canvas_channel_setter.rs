//! Thin bridge for `obs_canvas_set_channel` (#7080): C owns the canvas and
//! view layouts, the view lock and channel table, the source references and
//! activation, and the signal handlers, reached through the private adapters
//! of `obs-canvas-channel-setter-fields.c.h`; Rust orders the replacement.
use core::ffi::{c_longlong, c_void};
use core::ptr;

use obs_callback::ffi::calldata::{calldata, calldata_get_data, calldata_set_data};
use obs_util::ffi::bmem::bfree;

use crate::canvas_channel_setter::{self, Host};

unsafe extern "C" {
    fn obs_canvas_channel_setter_view(canvas: *mut c_void) -> *mut c_void;
    fn obs_canvas_channel_setter_flags(canvas: *const c_void) -> u32;
    fn obs_canvas_channel_setter_lock(view: *mut c_void);
    fn obs_canvas_channel_setter_unlock(view: *mut c_void);
    fn obs_canvas_channel_setter_get_ref(source: *mut c_void) -> *mut c_void;
    fn obs_canvas_channel_setter_release(source: *mut c_void);
    fn obs_canvas_channel_setter_channel(view: *const c_void, channel: u32) -> *mut c_void;
    fn obs_canvas_channel_setter_set_channel(view: *mut c_void, channel: u32, source: *mut c_void);
    fn obs_canvas_channel_setter_local(canvas: *mut c_void, data: *mut calldata);
    fn obs_canvas_channel_setter_global(data: *mut calldata);
    fn obs_canvas_channel_setter_view_type(view: *const c_void) -> u32;
    fn obs_canvas_channel_setter_activate(source: *mut c_void, view_type: u32);
    fn obs_canvas_channel_setter_deactivate(source: *mut c_void, view_type: u32);
}

/// A borrowed canvas pointer; the C caller owns it.
#[derive(Clone, Copy)]
struct Canvas(*mut c_void);

struct Setter;

impl Host for Setter {
    type Canvas = Canvas;
    type View = *mut c_void;
    type Source = *mut c_void;
    type Data = calldata;

    fn view(&mut self, canvas: Canvas) -> Self::View {
        // SAFETY: the ABI caller holds a live canvas.
        unsafe { obs_canvas_channel_setter_view(canvas.0) }
    }
    fn lock(&mut self, view: Self::View) {
        // SAFETY: the view belongs to the live canvas and is locked as in C.
        unsafe { obs_canvas_channel_setter_lock(view) }
    }
    fn source_get_ref(&mut self, source: Option<Self::Source>) -> Option<Self::Source> {
        // SAFETY: `source` is NULL or a live source, as required by C.
        let retained =
            unsafe { obs_canvas_channel_setter_get_ref(source.unwrap_or(ptr::null_mut())) };
        (!retained.is_null()).then_some(retained)
    }
    fn view_channel(&mut self, view: Self::View, channel: u32) -> Option<Self::Source> {
        // SAFETY: the view is locked and the channel is in range.
        let previous = unsafe { obs_canvas_channel_setter_channel(view.cast_const(), channel) };
        (!previous.is_null()).then_some(previous)
    }
    fn source_release(&mut self, source: Option<Self::Source>) {
        // SAFETY: the pointer is NULL or a reference this call owns.
        unsafe { obs_canvas_channel_setter_release(source.unwrap_or(ptr::null_mut())) }
    }
    fn unlock(&mut self, view: Self::View) {
        // SAFETY: the same locked view the original unlocks.
        unsafe { obs_canvas_channel_setter_unlock(view) }
    }

    fn data(
        &mut self,
        canvas: Canvas,
        channel: u32,
        prev_source: Option<Self::Source>,
        source: Option<Self::Source>,
    ) -> Self::Data {
        let mut data = calldata {
            stack: ptr::null_mut(),
            size: 0,
            capacity: 0,
            fixed: false,
        };
        let canvas = canvas.0;
        let prev_source = prev_source.unwrap_or(ptr::null_mut());
        let source = source.unwrap_or(ptr::null_mut());
        // `calldata_set_ptr` stores the pointer value, even when it is NULL;
        // `calldata_set_int` stores a `long long`.
        let channel = c_longlong::from(channel);
        // SAFETY: `data` is this call's own live payload; each value is a
        // local of the size the matching C inline helper stores.
        unsafe {
            calldata_set_data(
                &mut data,
                c"canvas".as_ptr(),
                (&raw const canvas).cast(),
                size_of::<*mut c_void>(),
            );
            calldata_set_data(
                &mut data,
                c"channel".as_ptr(),
                (&raw const channel).cast(),
                size_of::<c_longlong>(),
            );
            calldata_set_data(
                &mut data,
                c"prev_source".as_ptr(),
                (&raw const prev_source).cast(),
                size_of::<*mut c_void>(),
            );
            calldata_set_data(
                &mut data,
                c"source".as_ptr(),
                (&raw const source).cast(),
                size_of::<*mut c_void>(),
            );
        }
        data
    }
    fn signal_local(&mut self, canvas: Canvas, data: &mut Self::Data) {
        // SAFETY: the live canvas's handler and payload survive the callbacks.
        unsafe { obs_canvas_channel_setter_local(canvas.0, data) }
    }
    fn flags(&mut self, canvas: Canvas) -> u32 {
        // SAFETY: the caller holds the live canvas, also across callbacks.
        unsafe { obs_canvas_channel_setter_flags(canvas.0.cast_const()) }
    }
    fn signal_global(&mut self, data: &mut Self::Data) {
        // SAFETY: the core handler and the payload survive the callbacks.
        unsafe { obs_canvas_channel_setter_global(data) }
    }

    fn source_after_signals(
        &mut self,
        data: &Self::Data,
        current: Option<Self::Source>,
    ) -> Option<Self::Source> {
        let mut source: *mut c_void = current.unwrap_or(ptr::null_mut());
        // SAFETY: `data` is this call's live payload; `source` is writable for
        // the pointer size `calldata_get_ptr` reads. As in C, a missing field
        // leaves the current value untouched.
        unsafe {
            calldata_get_data(
                data,
                c"source".as_ptr(),
                (&raw mut source).cast(),
                size_of::<*mut c_void>(),
            );
        }
        (!source.is_null()).then_some(source)
    }
    fn view_set_channel(&mut self, view: Self::View, channel: u32, source: Option<Self::Source>) {
        // SAFETY: the view is locked and the channel is in range.
        unsafe {
            obs_canvas_channel_setter_set_channel(view, channel, source.unwrap_or(ptr::null_mut()))
        }
    }
    fn free_data(&mut self, data: Self::Data) {
        if !data.fixed {
            // SAFETY: as `calldata_free`: only a non-fixed stack was allocated
            // by libobs, and this payload is owned by this call.
            unsafe { bfree(data.stack.cast()) }
        }
    }
    fn view_get_type(&mut self, view: Self::View) -> u32 {
        // SAFETY: the canvas holds the live view through the activation calls.
        unsafe { obs_canvas_channel_setter_view_type(view.cast_const()) }
    }
    fn source_activate(&mut self, source: Self::Source, view_type: u32) {
        // SAFETY: the channel holds a reference to this source.
        unsafe { obs_canvas_channel_setter_activate(source, view_type) }
    }
    fn source_deactivate(&mut self, source: Self::Source, view_type: u32) {
        // SAFETY: `prev_source` is still referenced by this call.
        unsafe { obs_canvas_channel_setter_deactivate(source, view_type) }
    }
}

/// The replacement over the production adapters, what the export runs.
///
/// # Safety
/// `canvas` must be a live canvas (NULL is undefined, as in the original),
/// `source` NULL or a live source, and both must stay live through the
/// callbacks. The caller synchronizes channel changes as the original API does.
pub unsafe fn set_channel_bridge(canvas: *mut c_void, channel: u32, source: *mut c_void) {
    let source = (!source.is_null()).then_some(source);
    // SAFETY: the bridge's contract supplies the host's preconditions.
    unsafe {
        canvas_channel_setter::set_channel(&mut Setter, Canvas(canvas), channel, source);
    }
}

/// `obs_canvas_set_channel`, public in `obs.h`.
///
/// # Safety
/// As [`set_channel_bridge`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_canvas_set_channel(
    canvas: *mut c_void,
    channel: u32,
    source: *mut c_void,
) {
    // SAFETY: the C caller upholds the bridge's contract.
    unsafe { set_channel_bridge(canvas, channel, source) }
}
