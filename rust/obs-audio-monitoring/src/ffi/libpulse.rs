//! The part of libpulse's C API the PulseAudio monitor calls (#7711), as
//! `<pulse/pulseaudio.h>` declares it. libobs links libpulse itself
//! (`PulseAudio::PulseAudio`), so there is no `-sys` crate.
//!
//! The structs carry libpulse's names and the fields the monitor reads. The
//! layouts are libpulse's stable ABI; `pulse_layout_parity` compares them with
//! the C compiler's. [`pa_sink_info`], [`pa_server_info`] and
//! [`pa_timing_info`] are only ever read through a pointer libpulse lends, so
//! the first two end at the last field read.

#![cfg(all(
    feature = "pulseaudio",
    any(target_os = "linux", target_os = "freebsd")
))]
#![allow(non_camel_case_types)]

use std::ffi::{c_char, c_int, c_uint, c_void};

/// `pa_stream`.
#[repr(C)]
pub struct pa_stream {
    _opaque: [u8; 0],
}

/// `pa_context`.
#[repr(C)]
pub struct pa_context {
    _opaque: [u8; 0],
}

/// `pa_operation`.
#[repr(C)]
pub struct pa_operation {
    _opaque: [u8; 0],
}

/// `PA_CONTEXT_FAILED`.
pub const PA_CONTEXT_FAILED: c_int = 5;
/// `PA_CONTEXT_NOAUTOSPAWN`.
pub const PA_CONTEXT_NOAUTOSPAWN: c_uint = 1;

/// `PA_STREAM_READY`.
pub const PA_STREAM_READY: c_int = 2;
/// `PA_STREAM_FAILED`.
pub const PA_STREAM_FAILED: c_int = 3;
/// `PA_STREAM_TERMINATED`.
pub const PA_STREAM_TERMINATED: c_int = 4;
/// `PA_SEEK_RELATIVE`.
pub const PA_SEEK_RELATIVE: c_int = 0;

/// `pa_sample_spec`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct pa_sample_spec {
    pub format: c_int,
    pub rate: u32,
    pub channels: u8,
}

/// `pa_buffer_attr`.
#[repr(C)]
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct pa_buffer_attr {
    pub maxlength: u32,
    pub tlength: u32,
    pub prebuf: u32,
    pub minreq: u32,
    pub fragsize: u32,
}

/// `pa_timing_info`.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct pa_timing_info {
    pub timestamp: libc::timeval,
    pub synchronized_clocks: c_int,
    pub sink_usec: u64,
    pub source_usec: u64,
    pub transport_usec: u64,
    pub playing: c_int,
    pub write_index_corrupt: c_int,
    pub write_index: i64,
    pub read_index_corrupt: c_int,
    pub read_index: i64,
    pub configured_sink_usec: u64,
    pub configured_source_usec: u64,
    pub since_underrun: i64,
}

/// The start of `pa_sink_info`.
#[repr(C)]
pub struct pa_sink_info {
    pub name: *const c_char,
    pub index: u32,
    pub description: *const c_char,
    pub sample_spec: pa_sample_spec,
}

/// The start of `pa_server_info`.
#[repr(C)]
pub struct pa_server_info {
    pub user_name: *const c_char,
    pub host_name: *const c_char,
    pub server_version: *const c_char,
    pub server_name: *const c_char,
    pub sample_spec: pa_sample_spec,
    pub default_sink_name: *const c_char,
}

/// Any `pa_*_cb_t` the wrapper takes from its caller and hands on. It is never
/// called through this type.
pub type AnyCallback = Option<unsafe extern "C" fn()>;
/// `pa_context_notify_cb_t`.
pub type pa_context_notify_cb_t = Option<unsafe extern "C" fn(*mut pa_context, *mut c_void)>;
/// `pa_context_success_cb_t`.
pub type pa_context_success_cb_t =
    Option<unsafe extern "C" fn(*mut pa_context, c_int, *mut c_void)>;
/// `pa_stream_notify_cb_t`.
pub type pa_stream_notify_cb_t = Option<unsafe extern "C" fn(*mut pa_stream, *mut c_void)>;
/// `pa_stream_success_cb_t`.
pub type pa_stream_success_cb_t = Option<unsafe extern "C" fn(*mut pa_stream, c_int, *mut c_void)>;
/// `pa_free_cb_t`.
pub type pa_free_cb_t = Option<unsafe extern "C" fn(*mut c_void)>;

unsafe extern "C" {
    pub fn pa_sample_spec_valid(spec: *const pa_sample_spec) -> c_int;
    pub fn pa_frame_size(spec: *const pa_sample_spec) -> usize;
    pub fn pa_usec_to_bytes(usec: u64, spec: *const pa_sample_spec) -> usize;
    pub fn pa_sample_format_to_string(format: c_int) -> *const c_char;
    pub fn pa_timeval_age(tv: *const libc::timeval) -> u64;

    // The mainloop, its API and a property list are only handed around.
    pub fn pa_threaded_mainloop_new() -> *mut c_void;
    pub fn pa_threaded_mainloop_free(mainloop: *mut c_void);
    pub fn pa_threaded_mainloop_start(mainloop: *mut c_void) -> c_int;
    pub fn pa_threaded_mainloop_stop(mainloop: *mut c_void);
    pub fn pa_threaded_mainloop_lock(mainloop: *mut c_void);
    pub fn pa_threaded_mainloop_unlock(mainloop: *mut c_void);
    pub fn pa_threaded_mainloop_wait(mainloop: *mut c_void);
    pub fn pa_threaded_mainloop_signal(mainloop: *mut c_void, wait_for_accept: c_int);
    pub fn pa_threaded_mainloop_accept(mainloop: *mut c_void);
    pub fn pa_threaded_mainloop_get_api(mainloop: *mut c_void) -> *mut c_void;

    pub fn pa_proplist_new() -> *mut c_void;
    pub fn pa_proplist_free(proplist: *mut c_void);
    pub fn pa_proplist_sets(
        proplist: *mut c_void,
        key: *const c_char,
        value: *const c_char,
    ) -> c_int;

    pub fn pa_context_new_with_proplist(
        api: *mut c_void,
        name: *const c_char,
        proplist: *const c_void,
    ) -> *mut pa_context;
    pub fn pa_context_unref(context: *mut pa_context);
    pub fn pa_context_connect(
        context: *mut pa_context,
        server: *const c_char,
        flags: c_uint,
        spawn_api: *const c_void,
    ) -> c_int;
    pub fn pa_context_disconnect(context: *mut pa_context);
    pub fn pa_context_get_state(context: *const pa_context) -> c_int;
    pub fn pa_context_errno(context: *const pa_context) -> c_int;
    pub fn pa_context_set_state_callback(
        context: *mut pa_context,
        cb: pa_context_notify_cb_t,
        userdata: *mut c_void,
    );
    pub fn pa_context_set_subscribe_callback(
        context: *mut pa_context,
        cb: AnyCallback,
        userdata: *mut c_void,
    );
    pub fn pa_context_subscribe(
        context: *mut pa_context,
        mask: c_uint,
        cb: pa_context_success_cb_t,
        userdata: *mut c_void,
    ) -> *mut pa_operation;
    pub fn pa_context_get_server_info(
        context: *mut pa_context,
        cb: AnyCallback,
        userdata: *mut c_void,
    ) -> *mut pa_operation;
    pub fn pa_context_get_sink_info_list(
        context: *mut pa_context,
        cb: AnyCallback,
        userdata: *mut c_void,
    ) -> *mut pa_operation;
    pub fn pa_context_get_sink_info_by_name(
        context: *mut pa_context,
        name: *const c_char,
        cb: AnyCallback,
        userdata: *mut c_void,
    ) -> *mut pa_operation;
    pub fn pa_context_get_source_info_list(
        context: *mut pa_context,
        cb: AnyCallback,
        userdata: *mut c_void,
    ) -> *mut pa_operation;
    pub fn pa_context_get_source_info_by_name(
        context: *mut pa_context,
        name: *const c_char,
        cb: AnyCallback,
        userdata: *mut c_void,
    ) -> *mut pa_operation;
    pub fn pa_operation_get_state(operation: *const pa_operation) -> c_int;
    pub fn pa_operation_unref(operation: *mut pa_operation);
    pub fn pa_operation_cancel(operation: *mut pa_operation);

    pub fn pa_stream_new_with_proplist(
        context: *mut pa_context,
        name: *const c_char,
        spec: *const c_void,
        map: *const c_void,
        proplist: *mut c_void,
    ) -> *mut pa_stream;
    pub fn pa_stream_connect_playback(
        stream: *mut pa_stream,
        device: *const c_char,
        attr: *const c_void,
        flags: c_uint,
        volume: *const c_void,
        sync_stream: *mut pa_stream,
    ) -> c_int;
    pub fn pa_stream_set_write_callback(
        stream: *mut pa_stream,
        cb: AnyCallback,
        userdata: *mut c_void,
    );
    pub fn pa_stream_set_underflow_callback(
        stream: *mut pa_stream,
        cb: AnyCallback,
        userdata: *mut c_void,
    );

    pub fn pa_stream_get_state(stream: *const pa_stream) -> c_int;
    pub fn pa_stream_get_context(stream: *const pa_stream) -> *mut pa_context;
    pub fn pa_stream_set_state_callback(
        stream: *mut pa_stream,
        cb: pa_stream_notify_cb_t,
        userdata: *mut c_void,
    );
    pub fn pa_stream_disconnect(stream: *mut pa_stream) -> c_int;
    pub fn pa_stream_unref(stream: *mut pa_stream);
    pub fn pa_stream_is_corked(stream: *const pa_stream) -> c_int;
    pub fn pa_stream_cork(
        stream: *mut pa_stream,
        cork: c_int,
        cb: pa_stream_success_cb_t,
        userdata: *mut c_void,
    ) -> *mut pa_operation;
    pub fn pa_stream_get_timing_info(stream: *mut pa_stream) -> *const pa_timing_info;
    pub fn pa_stream_get_buffer_attr(stream: *mut pa_stream) -> *const pa_buffer_attr;
    pub fn pa_stream_set_buffer_attr(
        stream: *mut pa_stream,
        attr: *const pa_buffer_attr,
        cb: pa_stream_success_cb_t,
        userdata: *mut c_void,
    ) -> *mut pa_operation;
    pub fn pa_stream_begin_write(
        stream: *mut pa_stream,
        data: *mut *mut c_void,
        nbytes: *mut usize,
    ) -> c_int;
    pub fn pa_stream_cancel_write(stream: *mut pa_stream) -> c_int;
    pub fn pa_stream_write(
        stream: *mut pa_stream,
        data: *const c_void,
        nbytes: usize,
        free_cb: pa_free_cb_t,
        offset: i64,
        seek: c_int,
    ) -> c_int;
}
