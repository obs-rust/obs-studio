//! C ABI for `libobs/audio-monitoring/pulse/pulseaudio-wrapper.c.h`, and the
//! host its core runs on: the wrapper's five statics, its two mainloop
//! callbacks and every `pa_*` call.
//!
//! The file is internal to libobs (the header declares none of its functions
//! with `EXPORT`; `get_default_id()` and `devices_match()` are not even in it
//! for other units), so the symbols stay hidden
//! (`libobs/cmake/rust-hidden.d`). libpulse is linked only on Linux and
//! FreeBSD with `ENABLE_PULSEAUDIO`, so the module is compiled exactly there:
//! the `cfg` below follows the host and the `pulseaudio` feature, which
//! libobs-rust enables by default and `libobs/cmake/os-linux.cmake` and
//! `os-freebsd.cmake` set from `ENABLE_PULSEAUDIO`. The Tier 3 oracle's fake
//! libpulse answers the calls under `cargo test`.
//!
//! The signatures are the header's. The `pa_*` types cross as `*mut c_void`
//! (only lent, never inspected), `pa_context_state_t`, `pa_operation_state_t`,
//! `pa_subscription_mask_t` and `pa_stream_flags_t` as `u32`/`c_uint` (all
//! their values are non-negative and below 2^32), `int_fast32_t` as the host's
//! (as wide as `ffi::pulse_format::uint_fast32_t`), and `int wait_for_accept`
//! as `c_int`. Every `pa_*_cb_t` is [`Callback`]: the shim stores and forwards
//! them, never calls one, and libpulse calls each back as its own type.

#![cfg(all(
    feature = "pulseaudio",
    any(target_os = "linux", target_os = "freebsd")
))]

use std::ffi::{CStr, CString, c_char, c_int, c_uint, c_void};
use std::sync::atomic::{AtomicPtr, AtomicU64, Ordering};
use std::{mem, ptr};

use obs_util::ffi::bmem::{bfree, bmalloc};

use crate::ffi::libpulse::{
    PA_CONTEXT_FAILED, PA_CONTEXT_NOAUTOSPAWN, pa_context, pa_context_connect,
    pa_context_disconnect, pa_context_get_server_info, pa_context_get_sink_info_by_name,
    pa_context_get_sink_info_list, pa_context_get_source_info_by_name,
    pa_context_get_source_info_list, pa_context_get_state, pa_context_new_with_proplist,
    pa_context_set_state_callback, pa_context_set_subscribe_callback, pa_context_subscribe,
    pa_context_unref, pa_operation_cancel, pa_operation_get_state, pa_operation_unref,
    pa_proplist_free, pa_proplist_new, pa_proplist_sets, pa_server_info,
    pa_stream_connect_playback, pa_stream_new_with_proplist, pa_stream_set_underflow_callback,
    pa_stream_set_write_callback, pa_threaded_mainloop_accept, pa_threaded_mainloop_free,
    pa_threaded_mainloop_get_api, pa_threaded_mainloop_lock, pa_threaded_mainloop_new,
    pa_threaded_mainloop_signal, pa_threaded_mainloop_start, pa_threaded_mainloop_stop,
    pa_threaded_mainloop_unlock, pa_threaded_mainloop_wait,
};
use crate::ffi::pulse_monitor_state::RawLock;
use crate::pulse_context::{self as core, Host, Request};

/// `int_fast32_t`: as wide as `ffi::pulse_format::uint_fast32_t`, signed, on
/// the same hosts.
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

/// `struct pulseaudio_default_output`.
#[derive(Default)]
pub struct DefaultOutput {
    name: Option<CString>,
}

/// `pulseaudio-wrapper.c`'s file statics. `LOCK` is `pulseaudio_mutex`; it
/// orders every write of the others but the callback, which the mainloop
/// thread reads without it.
static LOCK: RawLock = RawLock::new();
static REFS: AtomicU64 = AtomicU64::new(0);
static MAINLOOP: AtomicPtr<c_void> = AtomicPtr::new(ptr::null_mut());
static CONTEXT: AtomicPtr<c_void> = AtomicPtr::new(ptr::null_mut());
static FAILED_CALLBACK: AtomicPtr<c_void> = AtomicPtr::new(ptr::null_mut());
/// `pulseaudio_abandoned`: a `pulseaudio_abandoned_cb`, or NULL.
static ABANDONED: AtomicPtr<c_void> = AtomicPtr::new(ptr::null_mut());

/// `pulseaudio_abandoned_cb`.
pub type AbandonedCallback = Option<unsafe extern "C" fn() -> bool>;

/// `pulseaudio_context_state_changed()`, on the mainloop thread.
unsafe extern "C" fn context_state_changed(context: *mut pa_context, _userdata: *mut c_void) {
    // SAFETY: the context libpulse calls back for.
    if unsafe { pa_context_get_state(context) } == PA_CONTEXT_FAILED {
        let callback = FAILED_CALLBACK.load(Ordering::Acquire);
        if !callback.is_null() {
            // SAFETY: only `set_failed_callback` stores here, and only a
            // `pulseaudio_context_failed_cb`, which takes no arguments.
            unsafe { mem::transmute::<*mut c_void, unsafe extern "C" fn()>(callback)() };
        }
    }
    pulseaudio_signal(0);
}

/// `pulseaudio_default_devices()`, on the mainloop thread.
unsafe extern "C" fn default_devices(
    _context: *mut c_void,
    info: *const pa_server_info,
    userdata: *mut c_void,
) {
    // SAFETY: the info libpulse lends to this call, or NULL when the query
    // failed, which the C dereferences.
    let name = unsafe { info.as_ref() }.map_or(ptr::null(), |info| info.default_sink_name);
    // SAFETY: the output `get_default_id()` waits with, which only this call
    // touches until it signals.
    let output = unsafe { &mut *userdata.cast::<DefaultOutput>() };
    // SAFETY: a NUL-terminated string of the info, or NULL.
    output.name = unsafe { cstr(name) }.map(CStr::to_owned);
    pulseaudio_signal(0);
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

/// The wrapper on libpulse. It holds nothing: the statics do.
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
        REFS.load(Ordering::Relaxed)
    }

    fn set_refs(&mut self, refs: u64) {
        REFS.store(refs, Ordering::Relaxed);
    }

    fn mainloop(&mut self) -> Option<*mut c_void> {
        let mainloop = MAINLOOP.load(Ordering::Acquire);
        (!mainloop.is_null()).then_some(mainloop)
    }

    fn set_mainloop(&mut self, mainloop: Option<*mut c_void>) {
        MAINLOOP.store(mainloop.unwrap_or(ptr::null_mut()), Ordering::Release);
    }

    fn context(&mut self) -> Option<*mut c_void> {
        let context = CONTEXT.load(Ordering::Acquire);
        (!context.is_null()).then_some(context)
    }

    fn set_context(&mut self, context: Option<*mut c_void>) {
        CONTEXT.store(context.unwrap_or(ptr::null_mut()), Ordering::Release);
    }

    fn set_failed_callback(&mut self, callback: Option<Self::FailedCallback>) {
        let callback = callback.map_or(ptr::null_mut(), |callback| callback as *mut c_void);
        FAILED_CALLBACK.store(callback, Ordering::Release);
    }

    fn mutex_lock(&mut self) {
        LOCK.lock();
    }

    fn mutex_unlock(&mut self) {
        LOCK.unlock();
    }

    fn mainloop_new(&mut self) -> Option<*mut c_void> {
        // SAFETY: a fresh mainloop, owned by the caller.
        let mainloop = unsafe { pa_threaded_mainloop_new() };
        (!mainloop.is_null()).then_some(mainloop)
    }

    fn mainloop_start(&mut self, mainloop: *mut c_void) {
        // SAFETY: a mainloop from `mainloop_new`, not started yet.
        unsafe { pa_threaded_mainloop_start(mainloop) };
    }

    fn mainloop_stop(&mut self, mainloop: *mut c_void) {
        // SAFETY: a started mainloop.
        unsafe { pa_threaded_mainloop_stop(mainloop) };
    }

    fn mainloop_free(&mut self, mainloop: *mut c_void) {
        // SAFETY: a stopped mainloop, freed once.
        unsafe { pa_threaded_mainloop_free(mainloop) };
    }

    fn mainloop_lock(&mut self, mainloop: *mut c_void) {
        // SAFETY: a live mainloop.
        unsafe { pa_threaded_mainloop_lock(mainloop) };
    }

    fn mainloop_unlock(&mut self, mainloop: *mut c_void) {
        // SAFETY: locked by this thread.
        unsafe { pa_threaded_mainloop_unlock(mainloop) };
    }

    fn mainloop_wait(&mut self, mainloop: *mut c_void) {
        // SAFETY: called with the mainloop lock held, as in C.
        unsafe { pa_threaded_mainloop_wait(mainloop) };
    }

    fn mainloop_signal(&mut self, mainloop: *mut c_void, wait_for_accept: bool) {
        // SAFETY: from the mainloop thread or with the lock held.
        unsafe { pa_threaded_mainloop_signal(mainloop, c_int::from(wait_for_accept)) };
    }

    fn mainloop_accept(&mut self, mainloop: *mut c_void) {
        // SAFETY: after `mainloop_signal(true)`.
        unsafe { pa_threaded_mainloop_accept(mainloop) };
    }

    fn mainloop_api(&mut self, mainloop: *mut c_void) -> *mut c_void {
        // SAFETY: a live mainloop; the api lives as long as it does.
        unsafe { pa_threaded_mainloop_get_api(mainloop) }
    }

    fn proplist_new(&mut self) -> *mut c_void {
        // SAFETY: a fresh proplist, freed by `proplist_free`.
        unsafe { pa_proplist_new() }
    }

    fn proplist_set(&mut self, proplist: *mut c_void, key: &CStr, value: &CStr) {
        // SAFETY: both strings are NUL-terminated; libpulse copies them.
        unsafe { pa_proplist_sets(proplist, key.as_ptr(), value.as_ptr()) };
    }

    fn proplist_free(&mut self, proplist: *mut c_void) {
        // SAFETY: freed once, after use.
        unsafe { pa_proplist_free(proplist) };
    }

    fn context_new(
        &mut self,
        api: *mut c_void,
        name: &CStr,
        proplist: *mut c_void,
    ) -> Option<*mut c_void> {
        // SAFETY: a live api and proplist; the context is freed by `context_unref`.
        let context = unsafe { pa_context_new_with_proplist(api, name.as_ptr(), proplist) };
        (!context.is_null()).then_some(context.cast())
    }

    fn context_set_state_callback(&mut self, context: *mut c_void) {
        // SAFETY: an unreferenced context of ours.
        unsafe {
            pa_context_set_state_callback(
                context.cast(),
                Some(context_state_changed),
                ptr::null_mut(),
            )
        };
    }

    fn context_connect(&mut self, context: *mut c_void) {
        // SAFETY: an unreferenced context of ours.
        unsafe {
            pa_context_connect(
                context.cast(),
                ptr::null(),
                PA_CONTEXT_NOAUTOSPAWN,
                ptr::null(),
            )
        };
    }

    fn context_state(&mut self, context: *mut c_void) -> u32 {
        // SAFETY: a live context; the state is a snapshot.
        let state = unsafe { pa_context_get_state(context.cast()) };
        // Every state is a small positive number.
        u32::try_from(state).unwrap_or(crate::pulse_monitor::CONTEXT_FAILED)
    }

    fn context_disconnect(&mut self, context: *mut c_void) {
        // SAFETY: a connected context of ours.
        unsafe { pa_context_disconnect(context.cast()) };
    }

    fn context_unref(&mut self, context: *mut c_void) {
        // SAFETY: a context of ours, unreferenced once.
        unsafe { pa_context_unref(context.cast()) };
    }

    fn context_set_subscribe_callback(
        &mut self,
        context: *mut c_void,
        callback: Callback,
        userdata: *mut c_void,
    ) {
        // SAFETY: the context is live and holds no lock here but the mainloop's.
        unsafe { pa_context_set_subscribe_callback(context.cast(), callback, userdata) };
    }

    fn context_subscribe_sinks(&mut self, context: *mut c_void, mask: u32) -> Option<*mut c_void> {
        // SAFETY: a ready context; the operation is unreferenced by the core.
        let operation =
            unsafe { pa_context_subscribe(context.cast(), mask, None, ptr::null_mut()) };
        (!operation.is_null()).then_some(operation.cast())
    }

    fn operation_start(
        &mut self,
        context: *mut c_void,
        request: Request,
        name: Option<&CStr>,
        callback: Callback,
        userdata: *mut c_void,
    ) -> Option<*mut c_void> {
        let context = context.cast();
        let name = name.map_or(ptr::null(), CStr::as_ptr);
        // SAFETY: a ready context, and the userdata its caller gave with the
        // callback of this very request.
        let operation = unsafe {
            match request {
                Request::SourceInfoList => {
                    pa_context_get_source_info_list(context, callback, userdata)
                }
                Request::SourceInfo => {
                    pa_context_get_source_info_by_name(context, name, callback, userdata)
                }
                Request::SinkInfoList => pa_context_get_sink_info_list(context, callback, userdata),
                Request::SinkInfo => {
                    pa_context_get_sink_info_by_name(context, name, callback, userdata)
                }
                Request::ServerInfo => pa_context_get_server_info(context, callback, userdata),
            }
        };
        (!operation.is_null()).then_some(operation.cast())
    }

    fn operation_state(&mut self, operation: *mut c_void) -> u32 {
        // SAFETY: a started operation, not unreferenced yet.
        let state = unsafe { pa_operation_get_state(operation.cast()) };
        // Never negative; anything else than running ends the wait.
        u32::try_from(state).unwrap_or(u32::MAX)
    }

    fn operation_unref(&mut self, operation: *mut c_void) {
        // SAFETY: a started operation, unreferenced once.
        unsafe { pa_operation_unref(operation.cast()) };
    }

    fn operation_cancel(&mut self, operation: *mut c_void) {
        // SAFETY: a started operation, not unreferenced yet, with the
        // mainloop locked.
        unsafe { pa_operation_cancel(operation.cast()) };
    }

    fn abandoned(&mut self) -> bool {
        let callback = ABANDONED.load(Ordering::Acquire);
        if callback.is_null() {
            return false;
        }
        // SAFETY: only `pulseaudio_set_abandoned_callback` stores here, and
        // only a `pulseaudio_abandoned_cb`.
        unsafe { mem::transmute::<*mut c_void, unsafe extern "C" fn() -> bool>(callback)() }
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
        let stream =
            unsafe { pa_stream_new_with_proplist(context.cast(), name, spec, map, proplist) };
        (!stream.is_null()).then_some(stream.cast())
    }

    fn stream_connect_playback(
        &mut self,
        stream: *mut c_void,
        device: Option<&CStr>,
        attr: *const c_void,
        flags: u32,
    ) -> i64 {
        let device = device.map_or(ptr::null(), CStr::as_ptr);
        // SAFETY: a stream from `stream_new`, connected once, with neither a
        // volume nor a stream to follow.
        i64::from(unsafe {
            pa_stream_connect_playback(
                stream.cast(),
                device,
                attr,
                flags,
                ptr::null(),
                ptr::null_mut(),
            )
        })
    }

    fn stream_set_write_callback(
        &mut self,
        stream: *mut c_void,
        callback: Callback,
        userdata: *mut c_void,
    ) {
        // SAFETY: a connected stream; the callback runs on the mainloop thread.
        unsafe { pa_stream_set_write_callback(stream.cast(), callback, userdata) };
    }

    fn stream_set_underflow_callback(
        &mut self,
        stream: *mut c_void,
        callback: Callback,
        userdata: *mut c_void,
    ) {
        // SAFETY: a connected stream; the callback runs on the mainloop thread.
        unsafe { pa_stream_set_underflow_callback(stream.cast(), callback, userdata) };
    }

    fn default_output_new(&mut self) -> Option<*mut DefaultOutput> {
        Some(Box::into_raw(Box::default()))
    }

    fn default_output_name(&mut self, output: *mut DefaultOutput) -> Option<&[u8]> {
        // SAFETY: `output` is live, and answered before the query returned.
        unsafe { &*output }.name.as_deref().map(CStr::to_bytes)
    }

    fn default_output_free(&mut self, output: *mut DefaultOutput) {
        // SAFETY: an output of ours, freed once.
        drop(unsafe { Box::from_raw(output) });
    }

    fn default_output_userdata(&mut self, output: *mut DefaultOutput) -> *mut c_void {
        // The C's `(void *)pdo`.
        output.cast()
    }

    fn default_devices_callback(&mut self) -> Callback {
        type InfoCallback = unsafe extern "C" fn(*mut c_void, *const pa_server_info, *mut c_void);
        // SAFETY: the server info query hands it to libpulse, which calls it
        // as the `pa_server_info_cb_t` it is.
        Some(unsafe { mem::transmute::<InfoCallback, unsafe extern "C" fn()>(default_devices) })
    }

    fn buffer_new(&mut self, size: usize) -> Option<*mut c_char> {
        // SAFETY: a bmem allocation, which C callers release with `bfree()`.
        let buffer = unsafe { bmalloc(size) }.cast::<c_char>();
        if buffer.is_null() {
            return None;
        }
        // SAFETY: `size` bytes of our own, as `bzalloc()` leaves them.
        unsafe { ptr::write_bytes(buffer, 0, size) };
        Some(buffer)
    }

    fn buffer_write(&mut self, buffer: *mut c_char, bytes: &[u8]) {
        // SAFETY: `buffer` was made with `size >= bytes.len()` by the core.
        unsafe { ptr::copy_nonoverlapping(bytes.as_ptr().cast(), buffer, bytes.len()) };
    }

    fn buffer_read(&mut self, buffer: *mut c_char) -> &[u8] {
        // SAFETY: a zeroed buffer the core filled with a NUL-terminated string.
        unsafe { CStr::from_ptr(buffer) }.to_bytes()
    }

    fn buffer_free(&mut self, buffer: *mut c_char) {
        // SAFETY: a buffer of ours, freed once.
        unsafe { bfree(buffer.cast()) };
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

/// Same contract as C `pulseaudio_set_abandoned_callback`.
#[unsafe(no_mangle)]
pub extern "C" fn pulseaudio_set_abandoned_callback(cb: AbandonedCallback) {
    let callback = cb.map_or(ptr::null_mut(), |callback| callback as *mut c_void);
    ABANDONED.store(callback, Ordering::Release);
}

/// Same contract as C `pulseaudio_wake_waiters`.
#[unsafe(no_mangle)]
pub extern "C" fn pulseaudio_wake_waiters() {
    core::wake_waiters(&mut Core);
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
