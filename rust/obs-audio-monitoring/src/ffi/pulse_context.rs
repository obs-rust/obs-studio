//! C ABI for `libobs/audio-monitoring/pulse/pulseaudio-wrapper-fields.c.h`.
//!
//! `audio-monitoring/pulse/pulseaudio-wrapper.c` is internal to libobs (the
//! header declares none of these with `EXPORT`; `get_default_id()` and
//! `devices_match()` are not even in it for other units), so the symbols stay
//! hidden (`libobs/cmake/rust-hidden.d`). The adapter that defines their
//! `obs_pulse_*` names is compiled only on Linux and FreeBSD with
//! `ENABLE_PULSEAUDIO`, so the shims are compiled exactly there: the `cfg`
//! below follows the `pulseaudio` feature, which libobs-rust enables by
//! default and `libobs/cmake/os-linux.cmake` and `os-freebsd.cmake` set from
//! `ENABLE_PULSEAUDIO`, and the host. Everywhere else the module is empty and
//! the Tier 3 oracle's fake libpulse is where the shims still run.
//!
//! The signatures are the header's. The `pa_*` types cross as `*mut c_void`
//! (only lent, never inspected), `pa_context_state_t`, `pa_operation_state_t`,
//! `pa_subscription_mask_t` and `pa_stream_flags_t` as `u32`/`c_uint` (all
//! their values are non-negative and below 2^32), `int_fast32_t` as the host's
//! (as wide as [`uint_fast32_t`]), and `int wait_for_accept` as `c_int`. Every
//! `pa_*_cb_t` is [`Callback`]: the shim stores and forwards them, never calls
//! one, and the adapter casts each back to its own type.

#![cfg(all(
    feature = "pulseaudio",
    any(target_os = "linux", target_os = "freebsd")
))]

use std::ffi::{CStr, c_char, c_int, c_uint, c_void};
use std::ptr;

use crate::ffi::pulse_format::uint_fast32_t;
use crate::pulse_context::{self as core, Host, Request};

/// `int_fast32_t`: as wide as [`uint_fast32_t`], signed, on the same hosts
// `int_fast32_t` is `long` where glibc widens `uint_fast32_t` to 64 bits and
// `int` everywhere else, so it follows the same list.
#[cfg(any(
    all(target_os = "linux", target_env = "gnu", target_pointer_width = "64"),
    all(target_os = "android", target_pointer_width = "64")
))]
#[allow(non_camel_case_types)]
pub type int_fast32_t = i64;
#[cfg(not(any(
    all(target_os = "linux", target_env = "gnu", target_pointer_width = "64"),
    all(target_os = "android", target_pointer_width = "64")
)))]
#[allow(non_camel_case_types)]
pub type int_fast32_t = i32;

/// A `pa_*_cb_t`, forwarded untouched.
pub type Callback = Option<unsafe extern "C" fn()>;

/// `struct pulseaudio_default_output`, opaque here.
pub type DefaultOutput = c_void;

unsafe extern "C" {
    fn obs_pulse_refs() -> uint_fast32_t;
    fn obs_pulse_set_refs(refs: uint_fast32_t);
    fn obs_pulse_mainloop() -> *mut c_void;
    fn obs_pulse_set_mainloop(mainloop: *mut c_void);
    fn obs_pulse_context() -> *mut c_void;
    fn obs_pulse_set_context(context: *mut c_void);
    fn obs_pulse_set_failed_callback(callback: Callback);
    fn obs_pulse_mutex_lock();
    fn obs_pulse_mutex_unlock();

    fn obs_pulse_mainloop_new() -> *mut c_void;
    fn obs_pulse_mainloop_start(mainloop: *mut c_void);
    fn obs_pulse_mainloop_stop(mainloop: *mut c_void);
    fn obs_pulse_mainloop_free(mainloop: *mut c_void);
    fn obs_pulse_mainloop_lock(mainloop: *mut c_void);
    fn obs_pulse_mainloop_unlock(mainloop: *mut c_void);
    fn obs_pulse_mainloop_wait(mainloop: *mut c_void);
    fn obs_pulse_mainloop_signal(mainloop: *mut c_void, wait_for_accept: bool);
    fn obs_pulse_mainloop_accept(mainloop: *mut c_void);
    fn obs_pulse_mainloop_api(mainloop: *mut c_void) -> *mut c_void;

    fn obs_pulse_proplist_new() -> *mut c_void;
    fn obs_pulse_proplist_set(proplist: *mut c_void, key: *const c_char, value: *const c_char);
    fn obs_pulse_proplist_free(proplist: *mut c_void);

    fn obs_pulse_context_new(
        api: *mut c_void,
        name: *const c_char,
        proplist: *mut c_void,
    ) -> *mut c_void;
    fn obs_pulse_context_set_state_callback(context: *mut c_void);
    fn obs_pulse_context_connect(context: *mut c_void);
    fn obs_pulse_context_state(context: *mut c_void) -> u32;
    fn obs_pulse_context_disconnect(context: *mut c_void);
    fn obs_pulse_context_unref(context: *mut c_void);
    fn obs_pulse_context_set_subscribe_callback(
        context: *mut c_void,
        callback: Callback,
        userdata: *mut c_void,
    );
    fn obs_pulse_context_subscribe_sinks(context: *mut c_void, mask: u32) -> *mut c_void;

    fn obs_pulse_operation_start(
        context: *mut c_void,
        request: c_int,
        name: *const c_char,
        callback: Callback,
        userdata: *mut c_void,
    ) -> *mut c_void;
    fn obs_pulse_operation_state(operation: *mut c_void) -> u32;
    fn obs_pulse_operation_unref(operation: *mut c_void);

    fn obs_pulse_stream_new(
        context: *mut c_void,
        name: *const c_char,
        spec: *const c_void,
        map: *const c_void,
        proplist: *mut c_void,
    ) -> *mut c_void;
    fn obs_pulse_stream_connect_playback(
        stream: *mut c_void,
        device: *const c_char,
        attr: *const c_void,
        flags: c_uint,
    ) -> int_fast32_t;
    fn obs_pulse_stream_set_write_callback(
        stream: *mut c_void,
        callback: Callback,
        userdata: *mut c_void,
    );
    fn obs_pulse_stream_set_underflow_callback(
        stream: *mut c_void,
        callback: Callback,
        userdata: *mut c_void,
    );

    fn obs_pulse_default_output_new() -> *mut DefaultOutput;
    fn obs_pulse_default_output_name(output: *mut DefaultOutput) -> *const c_char;
    fn obs_pulse_default_output_free(output: *mut DefaultOutput);
    fn obs_pulse_default_devices_callback() -> Callback;

    fn obs_pulse_buffer_new(size: usize) -> *mut c_char;
    fn obs_pulse_buffer_write(buffer: *mut c_char, bytes: *const c_void, size: usize);
    fn obs_pulse_buffer_free(buffer: *mut c_char);
}

/// The bytes of a NUL-terminated string, or `None` for NULL.
///
/// # Safety
///
/// `s` is null or a NUL-terminated string that outlives the result.
unsafe fn c_str<'a>(s: *const c_char) -> Option<&'a [u8]> {
    if s.is_null() {
        None
    } else {
        // SAFETY: the caller passes a NUL-terminated string.
        Some(unsafe { CStr::from_ptr(s) }.to_bytes())
    }
}

/// The C's `int_fast32_t` from a core result, which is `-1` or `0`.
fn fast32(ret: i64) -> int_fast32_t {
    // `int_fast32_t` is already `i64` where glibc widens it.
    #[allow(clippy::unnecessary_cast, clippy::cast_possible_truncation)]
    let ret = ret as int_fast32_t;
    ret
}

/// The C side of the wrapper: its five statics and every `pa_*` call, through
/// the private adapters. Nothing here holds state; the adapter does.
struct Core;

/// A NUL-terminated string as a `&CStr`, or `None` for NULL.
///
/// # Safety
///
/// `s` is null or a NUL-terminated string that outlives the result.
unsafe fn cstr<'a>(s: *const c_char) -> Option<&'a CStr> {
    if s.is_null() {
        None
    } else {
        // SAFETY: the caller passes a NUL-terminated string.
        Some(unsafe { CStr::from_ptr(s) })
    }
}

impl Host for Core {
    type Mainloop = *mut c_void;
    type Api = *mut c_void;
    type Proplist = *mut c_void;
    type Context = *mut c_void;
    type Operation = *mut c_void;
    type Stream = *mut c_void;
    type DefaultOutput = *mut DefaultOutput;
    type Callback = Callback;
    type UserData = *mut c_void;
    type FailedCallback = unsafe extern "C" fn();
    type SampleSpec = *const c_void;
    type ChannelMap = *const c_void;
    type BufferAttr = *const c_void;
    type Buffer = *mut c_char;

    fn refs(&mut self) -> u64 {
        // A no-op where uint_fast32_t is already 64 bits.
        #[allow(clippy::useless_conversion)]
        let refs = u64::from(unsafe { obs_pulse_refs() });
        refs
    }

    fn set_refs(&mut self, refs: u64) {
        // The core wraps at zero itself; the adapter truncates like the C.
        #[allow(clippy::unnecessary_cast)]
        let refs = refs as uint_fast32_t;
        // SAFETY: the static is this thread's, under pulseaudio_mutex.
        unsafe { obs_pulse_set_refs(refs) };
    }

    fn mainloop(&mut self) -> Option<*mut c_void> {
        // SAFETY: read under pulseaudio_mutex.
        let mainloop = unsafe { obs_pulse_mainloop() };
        (!mainloop.is_null()).then_some(mainloop)
    }

    fn set_mainloop(&mut self, mainloop: Option<*mut c_void>) {
        // SAFETY: written under pulseaudio_mutex.
        unsafe { obs_pulse_set_mainloop(mainloop.unwrap_or(ptr::null_mut())) };
    }

    fn context(&mut self) -> Option<*mut c_void> {
        // SAFETY: read under pulseaudio_mutex.
        let context = unsafe { obs_pulse_context() };
        (!context.is_null()).then_some(context)
    }

    fn set_context(&mut self, context: Option<*mut c_void>) {
        // SAFETY: written under pulseaudio_mutex.
        unsafe { obs_pulse_set_context(context.unwrap_or(ptr::null_mut())) };
    }

    fn set_failed_callback(&mut self, callback: Option<Self::FailedCallback>) {
        // SAFETY: one atomic release store, as in C.
        unsafe { obs_pulse_set_failed_callback(callback) };
    }

    fn mutex_lock(&mut self) {
        // SAFETY: every caller pairs this with `mutex_unlock`.
        unsafe { obs_pulse_mutex_lock() };
    }

    fn mutex_unlock(&mut self) {
        // SAFETY: held by `mutex_lock` on this thread.
        unsafe { obs_pulse_mutex_unlock() };
    }

    fn mainloop_new(&mut self) -> Option<*mut c_void> {
        // SAFETY: a fresh mainloop, owned by the caller.
        let mainloop = unsafe { obs_pulse_mainloop_new() };
        (!mainloop.is_null()).then_some(mainloop)
    }

    fn mainloop_start(&mut self, mainloop: *mut c_void) {
        // SAFETY: a mainloop from `mainloop_new`, not started yet.
        unsafe { obs_pulse_mainloop_start(mainloop) };
    }

    fn mainloop_stop(&mut self, mainloop: *mut c_void) {
        // SAFETY: a started mainloop.
        unsafe { obs_pulse_mainloop_stop(mainloop) };
    }

    fn mainloop_free(&mut self, mainloop: *mut c_void) {
        // SAFETY: a stopped mainloop, freed once.
        unsafe { obs_pulse_mainloop_free(mainloop) };
    }

    fn mainloop_lock(&mut self, mainloop: *mut c_void) {
        // SAFETY: a live mainloop.
        unsafe { obs_pulse_mainloop_lock(mainloop) };
    }

    fn mainloop_unlock(&mut self, mainloop: *mut c_void) {
        // SAFETY: locked by this thread.
        unsafe { obs_pulse_mainloop_unlock(mainloop) };
    }

    fn mainloop_wait(&mut self, mainloop: *mut c_void) {
        // SAFETY: called with the mainloop lock held, as in C.
        unsafe { obs_pulse_mainloop_wait(mainloop) };
    }

    fn mainloop_signal(&mut self, mainloop: *mut c_void, wait_for_accept: bool) {
        // SAFETY: from the mainloop thread or with the lock held.
        unsafe { obs_pulse_mainloop_signal(mainloop, wait_for_accept) };
    }

    fn mainloop_accept(&mut self, mainloop: *mut c_void) {
        // SAFETY: after `mainloop_signal(true)`.
        unsafe { obs_pulse_mainloop_accept(mainloop) };
    }

    fn mainloop_api(&mut self, mainloop: *mut c_void) -> *mut c_void {
        // SAFETY: a live mainloop; the api lives as long as it does.
        unsafe { obs_pulse_mainloop_api(mainloop) }
    }

    fn proplist_new(&mut self) -> *mut c_void {
        // SAFETY: a fresh proplist, freed by `proplist_free`.
        unsafe { obs_pulse_proplist_new() }
    }

    fn proplist_set(&mut self, proplist: *mut c_void, key: &CStr, value: &CStr) {
        // SAFETY: both strings are NUL-terminated; libpulse copies them.
        unsafe { obs_pulse_proplist_set(proplist, key.as_ptr(), value.as_ptr()) };
    }

    fn proplist_free(&mut self, proplist: *mut c_void) {
        // SAFETY: freed once, after use.
        unsafe { obs_pulse_proplist_free(proplist) };
    }

    fn context_new(
        &mut self,
        api: *mut c_void,
        name: &CStr,
        proplist: *mut c_void,
    ) -> Option<*mut c_void> {
        // SAFETY: a live api and proplist; the context is freed by `context_unref`.
        let context = unsafe { obs_pulse_context_new(api, name.as_ptr(), proplist) };
        (!context.is_null()).then_some(context)
    }

    fn context_set_state_callback(&mut self, context: *mut c_void) {
        // SAFETY: an unreferenced context of ours.
        unsafe { obs_pulse_context_set_state_callback(context) };
    }

    fn context_connect(&mut self, context: *mut c_void) {
        // SAFETY: an unreferenced context of ours.
        unsafe { obs_pulse_context_connect(context) };
    }

    fn context_state(&mut self, context: *mut c_void) -> u32 {
        // SAFETY: a live context; the state is a snapshot.
        unsafe { obs_pulse_context_state(context) }
    }

    fn context_disconnect(&mut self, context: *mut c_void) {
        // SAFETY: a connected context of ours.
        unsafe { obs_pulse_context_disconnect(context) };
    }

    fn context_unref(&mut self, context: *mut c_void) {
        // SAFETY: a context of ours, unreferenced once.
        unsafe { obs_pulse_context_unref(context) };
    }

    fn context_set_subscribe_callback(
        &mut self,
        context: *mut c_void,
        callback: Callback,
        userdata: *mut c_void,
    ) {
        // SAFETY: the context is live and holds no lock here but the mainloop's.
        unsafe { obs_pulse_context_set_subscribe_callback(context, callback, userdata) };
    }

    fn context_subscribe_sinks(&mut self, context: *mut c_void, mask: u32) -> Option<*mut c_void> {
        // SAFETY: a ready context; the operation is unreferenced by the core.
        let operation = unsafe { obs_pulse_context_subscribe_sinks(context, mask) };
        (!operation.is_null()).then_some(operation)
    }

    fn operation_start(
        &mut self,
        context: *mut c_void,
        request: Request,
        name: Option<&CStr>,
        callback: Callback,
        userdata: *mut c_void,
    ) -> Option<*mut c_void> {
        let request = match request {
            Request::SourceInfoList => 0,
            Request::SourceInfo => 1,
            Request::SinkInfoList => 2,
            Request::SinkInfo => 3,
            Request::ServerInfo => 4,
        };
        let name = name.map_or(ptr::null(), CStr::as_ptr);
        // SAFETY: a ready context, free of locks here, and the userdata the
        // callback was registered with.
        let operation =
            unsafe { obs_pulse_operation_start(context, request, name, callback, userdata) };
        (!operation.is_null()).then_some(operation)
    }

    fn operation_state(&mut self, operation: *mut c_void) -> u32 {
        // SAFETY: a started operation, not unreferenced yet.
        unsafe { obs_pulse_operation_state(operation) }
    }

    fn operation_unref(&mut self, operation: *mut c_void) {
        // SAFETY: a started operation, unreferenced once.
        unsafe { obs_pulse_operation_unref(operation) };
    }

    fn stream_new(
        &mut self,
        context: *mut c_void,
        name: Option<&CStr>,
        spec: *const c_void,
        map: *const c_void,
        proplist: *mut c_void,
    ) -> Option<*mut c_void> {
        let name = name.map_or(ptr::null(), CStr::as_ptr);
        // SAFETY: a ready context and the caller's sample spec and channel map.
        let stream = unsafe { obs_pulse_stream_new(context, name, spec, map, proplist) };
        (!stream.is_null()).then_some(stream)
    }

    fn stream_connect_playback(
        &mut self,
        stream: *mut c_void,
        device: Option<&CStr>,
        attr: *const c_void,
        flags: u32,
    ) -> i64 {
        let device = device.map_or(ptr::null(), CStr::as_ptr);
        // SAFETY: a stream from `stream_new`, connected once.
        // A no-op where int_fast32_t is already 64 bits.
        #[allow(clippy::useless_conversion)]
        let ret =
            i64::from(unsafe { obs_pulse_stream_connect_playback(stream, device, attr, flags) });
        ret
    }

    fn stream_set_write_callback(
        &mut self,
        stream: *mut c_void,
        callback: Callback,
        userdata: *mut c_void,
    ) {
        // SAFETY: a connected stream; the callback runs on the mainloop thread.
        unsafe { obs_pulse_stream_set_write_callback(stream, callback, userdata) };
    }

    fn stream_set_underflow_callback(
        &mut self,
        stream: *mut c_void,
        callback: Callback,
        userdata: *mut c_void,
    ) {
        // SAFETY: a connected stream; the callback runs on the mainloop thread.
        unsafe { obs_pulse_stream_set_underflow_callback(stream, callback, userdata) };
    }

    fn default_output_new(&mut self) -> Option<*mut DefaultOutput> {
        // SAFETY: a zeroed `struct pulseaudio_default_output`, freed by
        // `default_output_free`.
        let output = unsafe { obs_pulse_default_output_new() };
        (!output.is_null()).then_some(output)
    }

    fn default_output_name(&mut self, output: *mut DefaultOutput) -> Option<&[u8]> {
        // SAFETY: `output` is live and its name, when set, is a `bstrdup()` it
        // keeps until it is freed.
        unsafe { c_str(obs_pulse_default_output_name(output)) }
    }

    fn default_output_free(&mut self, output: *mut DefaultOutput) {
        // SAFETY: an output of ours, freed once.
        unsafe { obs_pulse_default_output_free(output) };
    }

    fn default_output_userdata(&mut self, output: *mut DefaultOutput) -> *mut c_void {
        // The C's `(void *)pdo`.
        output.cast()
    }

    fn default_devices_callback(&mut self) -> Callback {
        // SAFETY: a static C thunk; its address outlives the operation.
        unsafe { obs_pulse_default_devices_callback() }
    }

    fn buffer_new(&mut self, size: usize) -> Option<*mut c_char> {
        // SAFETY: a zeroed `bzalloc()` buffer, released by `buffer_free`.
        let buffer = unsafe { obs_pulse_buffer_new(size) };
        (!buffer.is_null()).then_some(buffer)
    }

    fn buffer_write(&mut self, buffer: *mut c_char, bytes: &[u8]) {
        // SAFETY: `buffer` was made with `size >= bytes.len()` by the core.
        unsafe { obs_pulse_buffer_write(buffer, bytes.as_ptr().cast(), bytes.len()) };
    }

    fn buffer_read(&mut self, buffer: *mut c_char) -> &[u8] {
        // SAFETY: a zeroed buffer the core filled with a NUL-terminated string.
        unsafe { CStr::from_ptr(buffer) }.to_bytes()
    }

    fn buffer_free(&mut self, buffer: *mut c_char) {
        // SAFETY: a buffer of ours, freed once.
        unsafe { obs_pulse_buffer_free(buffer) };
    }
}

/// Same contract as C `get_default_id`.
///
/// # Safety
///
/// `id` is a writable `char *`; the buffer stored there, when the allocation
/// succeeds, is the caller's and is released with `bfree()`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn get_default_id(id: *mut *mut c_char) {
    let buffer = core::get_default_id(&mut Core);
    // SAFETY: the caller's out parameter.
    unsafe { *id = buffer.unwrap_or(ptr::null_mut()) };
}

/// Same contract as C `devices_match`.
///
/// # Safety
///
/// `id1` and `id2` are null or NUL-terminated strings.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn devices_match(id1: *const c_char, id2: *const c_char) -> bool {
    // SAFETY: the caller's strings.
    let (id1, id2) = unsafe { (c_str(id1), c_str(id2)) };
    core::devices_match(&mut Core, id1, id2)
}

/// Same contract as C `pulseaudio_init`.
#[unsafe(no_mangle)]
pub extern "C" fn pulseaudio_init() -> int_fast32_t {
    fast32(core::init(&mut Core))
}

/// Same contract as C `pulseaudio_unref`.
#[unsafe(no_mangle)]
pub extern "C" fn pulseaudio_unref() {
    core::unref(&mut Core);
}

/// Same contract as C `pulseaudio_context_good`.
#[unsafe(no_mangle)]
pub extern "C" fn pulseaudio_context_good() -> bool {
    core::context_good(&mut Core)
}

/// Same contract as C `pulseaudio_set_context_failed_callback`.
#[unsafe(no_mangle)]
pub extern "C" fn pulseaudio_set_context_failed_callback(cb: Callback) {
    core::set_context_failed_callback(&mut Core, cb);
}

/// Same contract as C `pulseaudio_lock`.
#[unsafe(no_mangle)]
pub extern "C" fn pulseaudio_lock() {
    core::lock(&mut Core);
}

/// Same contract as C `pulseaudio_unlock`.
#[unsafe(no_mangle)]
pub extern "C" fn pulseaudio_unlock() {
    core::unlock(&mut Core);
}

/// Same contract as C `pulseaudio_wait`.
#[unsafe(no_mangle)]
pub extern "C" fn pulseaudio_wait() {
    core::wait(&mut Core);
}

/// Same contract as C `pulseaudio_signal`.
#[unsafe(no_mangle)]
pub extern "C" fn pulseaudio_signal(wait_for_accept: c_int) {
    core::signal(&mut Core, wait_for_accept != 0);
}

/// Same contract as C `pulseaudio_accept`.
#[unsafe(no_mangle)]
pub extern "C" fn pulseaudio_accept() {
    core::accept(&mut Core);
}

/// Same contract as C `pulseaudio_get_source_info_list`.
#[unsafe(no_mangle)]
pub extern "C" fn pulseaudio_get_source_info_list(
    cb: Callback,
    userdata: *mut c_void,
) -> int_fast32_t {
    fast32(core::get_source_info_list(&mut Core, cb, userdata))
}

/// Same contract as C `pulseaudio_get_source_info`.
///
/// # Safety
///
/// `name` is null or a NUL-terminated string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pulseaudio_get_source_info(
    cb: Callback,
    name: *const c_char,
    userdata: *mut c_void,
) -> int_fast32_t {
    // SAFETY: the caller's string.
    let name = unsafe { cstr(name) };
    fast32(core::get_source_info(&mut Core, cb, name, userdata))
}

/// Same contract as C `pulseaudio_get_sink_info_list`.
#[unsafe(no_mangle)]
pub extern "C" fn pulseaudio_get_sink_info_list(
    cb: Callback,
    userdata: *mut c_void,
) -> int_fast32_t {
    fast32(core::get_sink_info_list(&mut Core, cb, userdata))
}

/// Same contract as C `pulseaudio_get_sink_info`.
///
/// # Safety
///
/// `name` is null or a NUL-terminated string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pulseaudio_get_sink_info(
    cb: Callback,
    name: *const c_char,
    userdata: *mut c_void,
) -> int_fast32_t {
    // SAFETY: the caller's string.
    let name = unsafe { cstr(name) };
    fast32(core::get_sink_info(&mut Core, cb, name, userdata))
}

/// Same contract as C `pulseaudio_get_server_info`.
#[unsafe(no_mangle)]
pub extern "C" fn pulseaudio_get_server_info(cb: Callback, userdata: *mut c_void) -> int_fast32_t {
    fast32(core::get_server_info(&mut Core, cb, userdata))
}

/// Same contract as C `pulseaudio_stream_new`.
///
/// # Safety
///
/// `name` is null or a NUL-terminated string; `ss` and `map` are the caller's
/// `pa_sample_spec` and `pa_channel_map`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pulseaudio_stream_new(
    name: *const c_char,
    ss: *const c_void,
    map: *const c_void,
) -> *mut c_void {
    // SAFETY: the caller's string.
    let name = unsafe { cstr(name) };
    core::stream_new(&mut Core, name, ss, map).unwrap_or(ptr::null_mut())
}

/// Same contract as C `pulseaudio_connect_playback`.
///
/// # Safety
///
/// `s` is a stream from `pulseaudio_stream_new`; `name` is null or a
/// NUL-terminated string; `attr` is the caller's `pa_buffer_attr`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pulseaudio_connect_playback(
    s: *mut c_void,
    name: *const c_char,
    attr: *const c_void,
    flags: c_uint,
) -> int_fast32_t {
    // SAFETY: the caller's string.
    let name = unsafe { cstr(name) };
    fast32(core::connect_playback(&mut Core, s, name, attr, flags))
}

/// Same contract as C `pulseaudio_write_callback`.
///
/// # Safety
///
/// `p` is a stream from `pulseaudio_stream_new`; `cb` is a callback that may
/// run on the mainloop thread and must not block.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pulseaudio_write_callback(
    p: *mut c_void,
    cb: Callback,
    userdata: *mut c_void,
) {
    core::write_callback(&mut Core, p, cb, userdata);
}

/// Same contract as C `pulseaudio_set_underflow_callback`.
///
/// # Safety
///
/// `p` is a stream from `pulseaudio_stream_new`; `cb` is a callback that may
/// run on the mainloop thread and must not block.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pulseaudio_set_underflow_callback(
    p: *mut c_void,
    cb: Callback,
    userdata: *mut c_void,
) {
    core::set_underflow_callback(&mut Core, p, cb, userdata);
}

/// Same contract as C `pulseaudio_subscribe_sinks`.
#[unsafe(no_mangle)]
pub extern "C" fn pulseaudio_subscribe_sinks(cb: Callback, userdata: *mut c_void) -> int_fast32_t {
    fast32(core::subscribe_sinks(&mut Core, cb, userdata))
}
