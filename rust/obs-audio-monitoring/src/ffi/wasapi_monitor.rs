//! C ABI for `libobs/audio-monitoring/win32/wasapi-output.c.h` (#6800, the
//! lifecycle half).
//!
//! `wasapi-output.c.h` holds the playback half and includes the adapter,
//! `wasapi-output-adapter.c.h`, which keeps `struct audio_monitor` and every
//! COM object and answers these five symbols for the safe core in
//! [`crate::wasapi_monitor`]. The playback half's core,
//! [`crate::wasapi_playback`], asks the same adapter for its own steps
//! (`ffi/wasapi_playback.rs`). No COM type and no field of either struct
//! crosses either boundary: a monitor and a source are opaque pointers, and
//! each core only ever asks the adapter to take one of its steps.
//!
//! The five are declared in `obs-internal.h` and
//! `audio-monitoring/win32/wasapi-output-monitor.h`, both without `EXPORT`, and
//! hidden through `rust-hidden.d`: the playback core calls
//! `audio_monitor_init_wasapi()` and `audio_monitor_free_for_reconnect()`, and
//! the rest of libobs calls `audio_monitor_create()`, `_reset()` and
//! `_destroy()`. `init()`, `init_final()` and `free()` are called only from
//! this crate and stay private to it.
//!
//! Windows is the only host that calls them, and the only host whose C no
//! longer defines them: the pulse, coreaudio and null backends each keep
//! `audio_monitor_create()`, `_reset()` and `_destroy()` in C, so the module
//! is `#[cfg(windows)]` and those hosts have no second definition to collide
//! with.

use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::ptr;

use crate::wasapi_monitor::{self, Host, Log, MixFormat, OutputInfo, ResampleFormat};
use crate::wasapi_retry::Retry;

/// `WAVEFORMATEX`'s three fields `init_wasapi()` reads, as the adapter
/// reports them; `C`'s `struct wasapi_mix_format`.
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct MixFormatC {
    sample_rate: u32,
    channels: u32,
    channel_mask: u32,
}

/// `audio_output_get_info()`'s two fields the monitor uses; the C's
/// `struct wasapi_output_info`.
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct OutputInfoC {
    sample_rate: u32,
    speakers: c_int,
}

/// `struct resample_info` without its format, which the adapter derives from
/// `planar`; the C's `struct wasapi_resample_format`.
#[repr(C)]
#[derive(Clone, Copy)]
struct ResampleFormatC {
    sample_rate: u32,
    speakers: c_int,
    planar: bool,
}

impl From<MixFormatC> for MixFormat {
    fn from(value: MixFormatC) -> Self {
        Self {
            sample_rate: value.sample_rate,
            channels: value.channels,
            channel_mask: value.channel_mask,
        }
    }
}

impl From<OutputInfoC> for OutputInfo {
    fn from(value: OutputInfoC) -> Self {
        Self {
            sample_rate: value.sample_rate,
            speakers: value.speakers,
        }
    }
}

impl From<ResampleFormat> for ResampleFormatC {
    fn from(value: ResampleFormat) -> Self {
        Self {
            sample_rate: value.sample_rate,
            speakers: value.speakers,
            planar: value.planar,
        }
    }
}

// `enum wasapi_monitor_log` of `libobs/audio-monitoring/win32/wasapi-output-adapter.c.h`:
// `WASAPI_MONITOR_LOG_CREATE_ENUMERATOR = 0` and each next constant one more,
// in declaration order. `wasapi_monitor_log()` switches on these, so the
// numbers are the ABI between the shim and the adapter.
const KIND_CREATE_ENUMERATOR: c_int = 0;
const KIND_GET_DEVICE: c_int = 1;
const KIND_ACTIVATE: c_int = 2;
const KIND_GET_MIX_FORMAT: c_int = 3;
const KIND_NO_SPEAKER_LAYOUT: c_int = 4;
const KIND_GET_BUFFER_SIZE: c_int = 5;
const KIND_GET_RENDER_CLIENT: c_int = 6;
const KIND_START: c_int = 7;
const KIND_NO_DEVICE_ID: c_int = 8;

// The C constants' values, each next one the previous plus one.
const _: () = {
    assert!(KIND_CREATE_ENUMERATOR == 0); // WASAPI_MONITOR_LOG_CREATE_ENUMERATOR
    assert!(KIND_GET_DEVICE == 1); // WASAPI_MONITOR_LOG_GET_DEVICE
    assert!(KIND_ACTIVATE == 2); // WASAPI_MONITOR_LOG_ACTIVATE
    assert!(KIND_GET_MIX_FORMAT == 3); // WASAPI_MONITOR_LOG_GET_MIX_FORMAT
    assert!(KIND_NO_SPEAKER_LAYOUT == 4); // WASAPI_MONITOR_LOG_NO_SPEAKER_LAYOUT
    assert!(KIND_GET_BUFFER_SIZE == 5); // WASAPI_MONITOR_LOG_GET_BUFFER_SIZE
    assert!(KIND_GET_RENDER_CLIENT == 6); // WASAPI_MONITOR_LOG_GET_RENDER_CLIENT
    assert!(KIND_START == 7); // WASAPI_MONITOR_LOG_START
    assert!(KIND_NO_DEVICE_ID == 8); // WASAPI_MONITOR_LOG_NO_DEVICE_ID
};

/// The C's `enum wasapi_monitor_log`, the `kind` [`wasapi_monitor_log`]
/// switches on. The discriminants are the adapter's enum, not this enum's.
fn log_kind(log: Log) -> (c_int, i32, u32, u32) {
    match log {
        Log::CreateEnumerator { hr } => (KIND_CREATE_ENUMERATOR, hr, 0, 0),
        Log::GetDevice { hr } => (KIND_GET_DEVICE, hr, 0, 0),
        Log::Activate { hr } => (KIND_ACTIVATE, hr, 0, 0),
        Log::GetMixFormat { hr } => (KIND_GET_MIX_FORMAT, hr, 0, 0),
        Log::NoSpeakerLayout {
            channels,
            channel_mask,
        } => (KIND_NO_SPEAKER_LAYOUT, 0, channels, channel_mask),
        Log::GetBufferSize { hr } => (KIND_GET_BUFFER_SIZE, hr, 0, 0),
        Log::GetRenderClient { hr } => (KIND_GET_RENDER_CLIENT, hr, 0, 0),
        Log::Start { hr } => (KIND_START, hr, 0, 0),
        Log::NoDeviceId => (KIND_NO_DEVICE_ID, 0, 0, 0),
    }
}

unsafe extern "C" {
    fn wasapi_monitor_host_create() -> *mut c_void;
    fn wasapi_monitor_host_destroy(host: *mut c_void);

    fn wasapi_monitor_new() -> *mut c_void;
    fn wasapi_monitor_duplicate(monitor: *const c_void) -> *mut c_void;
    fn wasapi_monitor_install(monitor: *mut c_void, new_monitor: *const c_void);
    fn wasapi_monitor_release(monitor: *mut c_void);
    fn wasapi_monitor_set_source(monitor: *mut c_void, source: *mut c_void);
    fn wasapi_monitor_source(monitor: *const c_void) -> *mut c_void;
    fn wasapi_monitor_has_source(monitor: *const c_void) -> bool;
    fn wasapi_monitor_is_ignored(monitor: *const c_void) -> bool;
    fn wasapi_monitor_set_ignored(monitor: *mut c_void);
    fn wasapi_monitor_set_source_has_video(monitor: *mut c_void, source_has_video: bool);
    fn wasapi_monitor_init_playback_mutex(monitor: *mut c_void);
    fn wasapi_monitor_lock_playback(monitor: *mut c_void);
    fn wasapi_monitor_unlock_playback(monitor: *mut c_void);
    fn wasapi_monitor_set_device_id(monitor: *mut c_void, id: *const c_char);
    fn wasapi_monitor_device_id(monitor: *const c_void) -> *const c_char;
    fn wasapi_monitor_copy_device_id() -> *mut c_char;
    fn wasapi_monitor_free_device_id(id: *mut c_char);
    fn wasapi_monitor_device_id_is_current(id: *const c_char) -> bool;
    fn wasapi_monitor_register_if_current(monitor: *mut c_void, id: *const c_char) -> bool;
    fn wasapi_monitor_unregister(monitor: *mut c_void);
    fn wasapi_monitor_set_device_format(monitor: *mut c_void, sample_rate: u32, channels: u32);

    fn wasapi_monitor_output_flags(source: *const c_void) -> u32;
    fn wasapi_monitor_self_monitor_matches(source: *const c_void, id: *const c_char) -> bool;
    fn wasapi_monitor_add_capture_callback(monitor: *mut c_void);
    fn wasapi_monitor_remove_capture_callback(monitor: *mut c_void);
    fn wasapi_monitor_device_is_default(id: *const c_char) -> bool;
    fn wasapi_monitor_log(
        monitor: *const c_void,
        kind: c_int,
        hr: i32,
        channels: u32,
        channel_mask: u32,
    );

    fn wasapi_monitor_create_enumerator(host: *mut c_void) -> i32;
    fn wasapi_monitor_get_default_endpoint(host: *mut c_void) -> i32;
    fn wasapi_monitor_get_device(host: *mut c_void, id: *const c_char) -> i32;
    fn wasapi_monitor_activate(host: *mut c_void, monitor: *mut c_void) -> i32;
    fn wasapi_monitor_get_mix_format(host: *mut c_void, monitor: *mut c_void) -> i32;
    fn wasapi_monitor_initialize_stream(host: *mut c_void, monitor: *mut c_void) -> bool;
    fn wasapi_monitor_output_info() -> OutputInfoC;
    fn wasapi_monitor_mix_format(host: *const c_void) -> MixFormatC;
    fn wasapi_monitor_create_resampler(
        monitor: *mut c_void,
        to: ResampleFormatC,
        from: ResampleFormatC,
    ) -> bool;
    fn wasapi_monitor_destroy_resampler(monitor: *mut c_void);
    fn wasapi_monitor_buffer_size(monitor: *mut c_void) -> i32;
    fn wasapi_monitor_get_render_client(monitor: *mut c_void) -> i32;
    fn wasapi_monitor_start(monitor: *mut c_void) -> i32;
    fn wasapi_monitor_has_client(monitor: *const c_void) -> bool;
    fn wasapi_monitor_stop(monitor: *mut c_void);
    fn wasapi_monitor_release_client(monitor: *mut c_void);
    fn wasapi_monitor_has_render(monitor: *const c_void) -> bool;
    fn wasapi_monitor_release_render(monitor: *mut c_void);
    fn wasapi_monitor_finish_wasapi_init(host: *mut c_void);
    fn wasapi_monitor_deque_clear(monitor: *mut c_void);
    fn wasapi_monitor_free_buffer(monitor: *mut c_void);

    fn wasapi_monitor_retry_wait(monitor: *const c_void) -> u64;
    fn wasapi_monitor_set_retry(monitor: *mut c_void, wait: u64, at: u64);
    fn wasapi_playback_set_stream_lost(monitor: *mut c_void, lost: bool);
    fn wasapi_playback_now_ns() -> u64;
}

/// The bytes of a NUL-terminated monitoring device id, copied while NULL and
/// empty stay distinct.
fn owned(string: *const c_char) -> Option<Vec<u8>> {
    if string.is_null() {
        return None;
    }
    // SAFETY: `string` is a NUL-terminated copy from the adapter.
    Some(unsafe { CStr::from_ptr(string) }.to_bytes().to_vec())
}

/// Calls `f` with `id` as a C string, preserving NULL and empty.
fn with_c_id<R>(id: Option<&[u8]>, f: impl FnOnce(*const c_char) -> R) -> R {
    match id {
        None => f(ptr::null()),
        Some(id) => {
            let id = CString::new(id).expect("monitoring device id contains NUL");
            f(id.as_ptr())
        }
    }
}

/// Copies `obs->audio.monitoring_device_id` under `monitoring_mutex`.
///
/// # Safety
///
/// The monitor device id global is live; the adapter takes and releases
/// `monitoring_mutex` itself.
pub(crate) unsafe fn copy_monitoring_device_id() -> Option<Vec<u8>> {
    // SAFETY: the adapter copies the id under `monitoring_mutex`; ownership
    // of the copy passes to this call.
    unsafe {
        let id = wasapi_monitor_copy_device_id();
        let out = owned(id);
        wasapi_monitor_free_device_id(id);
        out
    }
}

/// Copies the monitor-owned monitoring device id without taking
/// `monitoring_mutex` (#8045).
///
/// # Safety
///
/// `monitor` is a live monitor and its `playback_mutex` is held when the
/// caller is the playback path, so the snapshot cannot be replaced while it
/// is copied.
pub(crate) unsafe fn monitor_device_id(monitor: *const c_void) -> Option<Vec<u8>> {
    if monitor.is_null() {
        return None;
    }
    // SAFETY: the adapter returns the monitor's snapshot, which is copied
    // before the lock is released and never freed here.
    unsafe { owned(wasapi_monitor_device_id(monitor)) }
}

/// The state of one `audio_monitor_init_wasapi()` call: the enumerator, the
/// endpoint and the mix format, which are that function's C locals. Bounded to
/// one call, so a create and a reset each get their own.
struct Adapter {
    host: *mut c_void,
}

impl Adapter {
    /// A host, or `None` if it could not be allocated, which the C's own
    /// allocations do not contemplate either.
    fn new() -> Option<Self> {
        // SAFETY: no argument; the adapter allocates it.
        let host = unsafe { wasapi_monitor_host_create() };
        (!host.is_null()).then_some(Self { host })
    }
}

impl Drop for Adapter {
    fn drop(&mut self) {
        // SAFETY: created by `Adapter::new`, dropped once.
        unsafe { wasapi_monitor_host_destroy(self.host) };
    }
}

impl Host for Adapter {
    type Monitor = *mut c_void;
    type Source = *mut c_void;

    fn new_monitor(&mut self) -> Self::Monitor {
        // SAFETY: no argument; the adapter allocates it.
        unsafe { wasapi_monitor_new() }
    }

    fn duplicate(&mut self, monitor: Self::Monitor) -> Self::Monitor {
        // SAFETY: a monitor the adapter returned.
        unsafe { wasapi_monitor_duplicate(monitor) }
    }

    fn install(&mut self, monitor: Self::Monitor, new_monitor: Self::Monitor) {
        // SAFETY: both are monitors the adapter returned.
        unsafe { wasapi_monitor_install(monitor, new_monitor) };
    }

    fn release_monitor(&mut self, monitor: Self::Monitor) {
        // SAFETY: a monitor the adapter returned, released once.
        unsafe { wasapi_monitor_release(monitor) };
    }

    fn set_source(&mut self, monitor: Self::Monitor, source: Self::Source) {
        // SAFETY: a monitor the adapter returned and the source it is for.
        unsafe { wasapi_monitor_set_source(monitor, source) };
    }

    fn source(&mut self, monitor: Self::Monitor) -> Self::Source {
        // SAFETY: a monitor the adapter returned.
        unsafe { wasapi_monitor_source(monitor) }
    }

    fn has_source(&mut self, monitor: Self::Monitor) -> bool {
        // SAFETY: a monitor the adapter returned.
        unsafe { wasapi_monitor_has_source(monitor) }
    }

    fn is_ignored(&mut self, monitor: Self::Monitor) -> bool {
        // SAFETY: a monitor the adapter returned.
        unsafe { wasapi_monitor_is_ignored(monitor) }
    }

    fn set_ignored(&mut self, monitor: Self::Monitor) {
        // SAFETY: a monitor the adapter returned.
        unsafe { wasapi_monitor_set_ignored(monitor) };
    }

    fn set_source_has_video(&mut self, monitor: Self::Monitor, source_has_video: bool) {
        // SAFETY: a monitor the adapter returned.
        unsafe { wasapi_monitor_set_source_has_video(monitor, source_has_video) };
    }

    fn init_playback_mutex(&mut self, monitor: Self::Monitor) {
        // SAFETY: a monitor the adapter returned.
        unsafe { wasapi_monitor_init_playback_mutex(monitor) };
    }

    fn lock_playback(&mut self, monitor: Self::Monitor) {
        // SAFETY: a monitor the adapter returned.
        unsafe { wasapi_monitor_lock_playback(monitor) };
    }

    fn unlock_playback(&mut self, monitor: Self::Monitor) {
        // SAFETY: a monitor the adapter returned, locked by `lock_playback`.
        unsafe { wasapi_monitor_unlock_playback(monitor) };
    }

    fn set_device_id(&mut self, monitor: Self::Monitor, id: Option<&[u8]>) {
        with_c_id(id, |id| {
            // SAFETY: a monitor the adapter returned; the adapter copies `id`.
            unsafe { wasapi_monitor_set_device_id(monitor, id) };
        });
    }

    fn monitoring_device_id(&mut self) -> Option<Vec<u8>> {
        // SAFETY: the adapter copies the id under `monitoring_mutex`.
        unsafe { copy_monitoring_device_id() }
    }

    fn device_id_is_current(&mut self, id: Option<&[u8]>) -> bool {
        with_c_id(id, |id| {
            // SAFETY: the adapter compares the snapshot under `monitoring_mutex`.
            unsafe { wasapi_monitor_device_id_is_current(id) }
        })
    }

    fn register_monitor_if_current(&mut self, monitor: Self::Monitor, id: Option<&[u8]>) -> bool {
        with_c_id(id, |id| {
            // SAFETY: the adapter compares and pushes under `monitoring_mutex`.
            unsafe { wasapi_monitor_register_if_current(monitor, id) }
        })
    }

    fn unregister_monitor(&mut self, monitor: Self::Monitor) {
        // SAFETY: a monitor the adapter returned.
        unsafe { wasapi_monitor_unregister(monitor) };
    }

    fn set_device_format(&mut self, monitor: Self::Monitor, sample_rate: u32, channels: u32) {
        // SAFETY: a monitor the adapter returned.
        unsafe { wasapi_monitor_set_device_format(monitor, sample_rate, channels) };
    }

    fn output_flags(&mut self, source: Self::Source) -> u32 {
        // SAFETY: a source the adapter handed out.
        unsafe { wasapi_monitor_output_flags(source) }
    }

    fn self_monitor_matches(&mut self, source: Self::Source, id: Option<&[u8]>) -> bool {
        with_c_id(id, |id| {
            // SAFETY: a source the adapter handed out and the owned snapshot.
            unsafe { wasapi_monitor_self_monitor_matches(source, id) }
        })
    }

    fn add_capture_callback(&mut self, monitor: Self::Monitor) {
        // SAFETY: a monitor the adapter returned, with its source set.
        unsafe { wasapi_monitor_add_capture_callback(monitor) };
    }

    fn remove_capture_callback(&mut self, monitor: Self::Monitor) {
        // SAFETY: a monitor the adapter returned, with its source set.
        unsafe { wasapi_monitor_remove_capture_callback(monitor) };
    }

    fn device_is_default(&mut self, id: Option<&[u8]>) -> bool {
        with_c_id(id, |id| {
            // SAFETY: compares the owned snapshot with "default".
            unsafe { wasapi_monitor_device_is_default(id) }
        })
    }

    fn log(&mut self, monitor: Self::Monitor, log: Log) {
        let (kind, hr, channels, channel_mask) = log_kind(log);
        // SAFETY: a monitor the adapter returned.
        unsafe { wasapi_monitor_log(monitor, kind, hr, channels, channel_mask) };
    }

    fn clock_ns(&mut self) -> u64 {
        // SAFETY: no argument.
        unsafe { wasapi_playback_now_ns() }
    }

    fn set_retry(&mut self, monitor: Self::Monitor, retry: Retry) {
        // SAFETY: a monitor the adapter returned.
        unsafe { wasapi_monitor_set_retry(monitor, retry.wait_ns, retry.at_ns) };
    }

    fn set_stream_lost(&mut self, monitor: Self::Monitor, lost: bool) {
        // SAFETY: a monitor the adapter returned.
        unsafe { wasapi_playback_set_stream_lost(monitor, lost) };
    }

    fn is_retrying(&mut self, monitor: Self::Monitor) -> bool {
        // SAFETY: a monitor the adapter returned.
        unsafe { wasapi_monitor_retry_wait(monitor) != 0 }
    }

    fn create_enumerator(&mut self) -> i32 {
        // SAFETY: this call's own host.
        unsafe { wasapi_monitor_create_enumerator(self.host) }
    }

    fn get_default_endpoint(&mut self) -> i32 {
        // SAFETY: this call's own host, with its enumerator created.
        unsafe { wasapi_monitor_get_default_endpoint(self.host) }
    }

    fn get_device(&mut self, id: Option<&[u8]>) -> i32 {
        with_c_id(id, |id| {
            // SAFETY: this call's own host, with its enumerator created.
            unsafe { wasapi_monitor_get_device(self.host, id) }
        })
    }

    fn activate_client(&mut self, monitor: Self::Monitor) -> i32 {
        // SAFETY: this call's own host, with its endpoint opened.
        unsafe { wasapi_monitor_activate(self.host, monitor) }
    }

    fn get_mix_format(&mut self, monitor: Self::Monitor) -> i32 {
        // SAFETY: this call's own host, and a monitor the adapter returned.
        unsafe { wasapi_monitor_get_mix_format(self.host, monitor) }
    }

    fn initialize_stream(&mut self, monitor: Self::Monitor) -> bool {
        // SAFETY: this call's own host, with its mix format.
        unsafe { wasapi_monitor_initialize_stream(self.host, monitor) }
    }

    fn output_info(&mut self) -> OutputInfo {
        // SAFETY: reads the global the adapter renames.
        unsafe { wasapi_monitor_output_info() }.into()
    }

    fn mix_format(&mut self) -> MixFormat {
        // SAFETY: this call's own host, with its mix format.
        unsafe { wasapi_monitor_mix_format(self.host) }.into()
    }

    fn create_resampler(
        &mut self,
        monitor: Self::Monitor,
        to: ResampleFormat,
        from: ResampleFormat,
    ) -> bool {
        // SAFETY: a monitor the adapter returned.
        unsafe { wasapi_monitor_create_resampler(monitor, to.into(), from.into()) }
    }

    fn destroy_resampler(&mut self, monitor: Self::Monitor) {
        // SAFETY: a monitor the adapter returned.
        unsafe { wasapi_monitor_destroy_resampler(monitor) };
    }

    fn buffer_size(&mut self, monitor: Self::Monitor) -> i32 {
        // SAFETY: a monitor the adapter returned, with its client.
        unsafe { wasapi_monitor_buffer_size(monitor) }
    }

    fn get_render_client(&mut self, monitor: Self::Monitor) -> i32 {
        // SAFETY: a monitor the adapter returned, with its client.
        unsafe { wasapi_monitor_get_render_client(monitor) }
    }

    fn start_client(&mut self, monitor: Self::Monitor) -> i32 {
        // SAFETY: a monitor the adapter returned, with its client.
        unsafe { wasapi_monitor_start(monitor) }
    }

    fn has_client(&mut self, monitor: Self::Monitor) -> bool {
        // SAFETY: a monitor the adapter returned.
        unsafe { wasapi_monitor_has_client(monitor) }
    }

    fn stop_client(&mut self, monitor: Self::Monitor) {
        // SAFETY: a monitor the adapter returned, with its client.
        unsafe { wasapi_monitor_stop(monitor) };
    }

    fn release_client(&mut self, monitor: Self::Monitor) {
        // SAFETY: a monitor the adapter returned.
        unsafe { wasapi_monitor_release_client(monitor) };
    }

    fn has_render(&mut self, monitor: Self::Monitor) -> bool {
        // SAFETY: a monitor the adapter returned.
        unsafe { wasapi_monitor_has_render(monitor) }
    }

    fn release_render(&mut self, monitor: Self::Monitor) {
        // SAFETY: a monitor the adapter returned.
        unsafe { wasapi_monitor_release_render(monitor) };
    }

    fn finish_wasapi_init(&mut self) {
        // SAFETY: this call's own host.
        unsafe { wasapi_monitor_finish_wasapi_init(self.host) };
    }

    fn deque_clear(&mut self, monitor: Self::Monitor) {
        // SAFETY: a monitor the adapter returned.
        unsafe { wasapi_monitor_deque_clear(monitor) };
    }

    fn free_buffer(&mut self, monitor: Self::Monitor) {
        // SAFETY: a monitor the adapter returned.
        unsafe { wasapi_monitor_free_buffer(monitor) };
    }
}

/// Runs `f` with a host for one call, or answers `fallback` if none could be
/// allocated.
fn with_host<R>(fallback: R, f: impl FnOnce(&mut Adapter) -> R) -> R {
    match Adapter::new() {
        Some(mut adapter) => f(&mut adapter),
        None => fallback,
    }
}

/// `audio_monitor_init_wasapi_with_id()` over the monitor-owned snapshot,
/// for the playback reconnect that reads it under `playback_mutex` (#8045).
/// The snapshot is not replaced here; `playback_mutex` protects it.
///
/// # Safety
///
/// `monitor` is a monitor the adapter returned, with its source set, or null.
pub(crate) unsafe fn init_wasapi_with_id(monitor: *mut c_void, id: Option<&[u8]>) -> bool {
    if monitor.is_null() {
        return false;
    }
    with_host(false, |adapter| {
        wasapi_monitor::init_wasapi_with_id(adapter, monitor, id)
    })
}

/// `audio_monitor_create()`: the monitor for `source`, owned by the caller
/// after this, or null if it could not be created. `init_final()` records the
/// source's video flag before the callback is added.
///
/// A null `source` is no monitor: `audio_monitor_init()` stores it and reads
/// its `source->info.output_flags`, so the C only ever gets the source whose
/// monitoring libobs just validated, and a null one creates nothing.
///
/// # Safety
///
/// `source` is an `obs_source_t *` libobs keeps alive for as long as the
/// monitor, as the C requires.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn audio_monitor_create(source: *mut c_void) -> *mut c_void {
    if source.is_null() {
        return core::ptr::null_mut();
    }
    with_host(
        core::ptr::null_mut(),
        |adapter| match wasapi_monitor::create(adapter, source) {
            Some(monitor) => monitor,
            None => core::ptr::null_mut(),
        },
    )
}

/// `audio_monitor_reset()`: re-initializes `monitor` in place for its source.
///
/// # Safety
///
/// `monitor` is a monitor `audio_monitor_create()` returned that the caller
/// still owns; the C dereferences it.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn audio_monitor_reset(monitor: *mut c_void) {
    if monitor.is_null() {
        return;
    }
    with_host((), |adapter| wasapi_monitor::reset(adapter, monitor));
}

/// `audio_monitor_reset_finish()`: nothing to do, [`audio_monitor_reset`]
/// finished each reset already (#7981).
#[unsafe(no_mangle)]
pub extern "C" fn audio_monitor_reset_finish() {}

/// `audio_monitor_destroy()`: frees `monitor` and unregisters it. A null
/// pointer, which the C dereferences, is ignored.
///
/// # Safety
///
/// `monitor` is a monitor `audio_monitor_create()` returned, released once.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn audio_monitor_destroy(monitor: *mut c_void) {
    with_host((), |adapter| {
        wasapi_monitor::destroy(adapter, (!monitor.is_null()).then_some(monitor));
    });
}

/// `audio_monitor_init_wasapi()`: opens the monitored endpoint and starts its
/// stream, or logs why it could not. Called by the C playback path too.
///
/// # Safety
///
/// `monitor` is a monitor `audio_monitor_create()` returned, with its source
/// set; the C dereferences it.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn audio_monitor_init_wasapi(monitor: *mut c_void) -> bool {
    if monitor.is_null() {
        return false;
    }
    with_host(false, |adapter| {
        wasapi_monitor::init_wasapi(adapter, monitor)
    })
}

/// `audio_monitor_free_for_reconnect()`: drops the stream and keeps the
/// monitor, so the playback path can open it again.
///
/// # Safety
///
/// `monitor` is a monitor `audio_monitor_create()` returned; the C
/// dereferences it.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn audio_monitor_free_for_reconnect(monitor: *mut c_void) {
    if monitor.is_null() {
        return;
    }
    with_host((), |adapter| {
        wasapi_monitor::free_for_reconnect(adapter, monitor)
    });
}
