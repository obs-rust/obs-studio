//! The PulseAudio output monitor's host: the safe core
//! (`crate::pulse_output`) on libpulse and libobs (#7072, #7711).
//!
//! The monitor and its stream are Rust's ([`super::pulse_monitor_state`],
//! [`super::pulse_stream`]). libpulse is called directly, its context through
//! the port of `pulseaudio-wrapper.c.h` ([`super::pulse_context`]). What
//! libobs still stores in C - the monitor list, its mutex and the source's
//! fields - and every other libobs service is one method of [`Libobs`], so
//! the Tier 3 oracle runs this same host on its fake libobs.
//!
//! `audio_monitor_create()`, `audio_monitor_reset()`,
//! `audio_monitor_reset_finish()` and `audio_monitor_destroy()` are the C
//! names `obs-internal.h` declares without `EXPORT`; the existing
//! hidden-symbol list (`obs-audio-monitoring-wasapi_monitor.txt`) covers all
//! four. They need
//! libobs itself, so they come with the `libobs-adapters` feature.

#![cfg(all(
    feature = "pulseaudio",
    any(target_os = "linux", target_os = "freebsd")
))]

use std::ffi::{CStr, CString, c_char, c_int, c_uint, c_ulong, c_void};
use std::io::Read;
use std::marker::PhantomData;
use std::mem;
use std::ptr;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

use obs_media_io::ffi::audio_io::{audio_output_info, resample_info};
use obs_util::ffi::bmem::bfree;

use super::libpulse::{
    pa_buffer_attr, pa_context_errno, pa_frame_size, pa_sample_format_to_string,
    pa_sample_spec_valid, pa_server_info, pa_sink_info, pa_usec_to_bytes,
};
use super::pulse_context::{
    self, Callback, get_default_id, pulseaudio_context_good, pulseaudio_get_server_info,
    pulseaudio_get_sink_info, pulseaudio_init, pulseaudio_lock, pulseaudio_set_abandoned_callback,
    pulseaudio_set_context_failed_callback, pulseaudio_signal, pulseaudio_subscribe_sinks,
    pulseaudio_unlock, pulseaudio_unref, pulseaudio_wake_waiters,
};
use super::pulse_format::{pulseaudio_channel_map, pulseaudio_monitor_process_volume};
use super::pulse_monitor_state::{AudioMonitor, Config, NotedReset, Playback as PlaybackState};
pub use super::pulse_monitor_state::{RawLock, SinkEvents};
use super::pulse_stream::{Buffer, Stream};
use crate::pulse_format::{self, DropSplit};
use crate::pulse_monitor::{self, SinkResult};
use crate::pulse_output::{self as core, Audio, Host, MAX_AV_PLANES, Timing};
use crate::pulse_stream_flags::{self, INVALID_INDEX};

/// `LOG_ERROR`, `LOG_WARNING` and `LOG_INFO` of `util/base.h`.
const LOG_ERROR: c_int = 100;
const LOG_WARNING: c_int = 200;
const LOG_INFO: c_int = 300;

/// `AUDIO_FORMAT_FLOAT_PLANAR`.
const FORMAT_FLOAT_PLANAR: c_int = 8;

/// `struct audio_data` of `media-io/audio-io.h`.
#[repr(C)]
pub struct AudioData {
    pub data: [*mut u8; MAX_AV_PLANES],
    pub frames: u32,
    pub timestamp: u64,
}

/// `obs_source_audio_capture_t`.
pub type CaptureCallback = unsafe extern "C" fn(*mut c_void, *mut c_void, *const AudioData, bool);
/// `os_task_t`.
pub type Task = unsafe extern "C" fn(*mut c_void);

/// What the monitor asks of libobs. Every method is one libobs call or one
/// field access; the pointers are libobs' own objects, passed back untouched.
///
/// # Safety
///
/// Each method does what the C function or field it names does, for the
/// arguments that function takes, and what it returns is what that returns.
pub unsafe trait Libobs: 'static {
    /// The sink-event queue's state, one per libobs.
    fn sink_events() -> &'static SinkEvents;

    /// `blog()`. A log handler gets the format, so every line passes the
    /// original one with its arguments.
    const BLOG: unsafe extern "C" fn(level: c_int, format: *const c_char, ...);

    /// Copies `obs->audio.monitoring_device_id` under `monitoring_mutex`.
    fn copy_monitoring_device_id() -> *mut c_char;
    /// Frees a copy returned by [`Self::copy_monitoring_device_id`].
    fn free_monitoring_device_id(id: *mut c_char);
    /// Under `monitoring_mutex`, whether the current monitoring device id is
    /// exactly `id` (NULL only matches NULL).
    fn device_id_is_current(id: *const c_char) -> bool;
    /// `audio_output_get_info(obs->audio.audio)`.
    fn audio_output_info() -> *const audio_output_info;
    /// `obs_reset_audio_monitoring()`.
    fn reset_audio_monitoring();
    /// `pthread_mutex_lock(&obs->audio.monitoring_mutex)`.
    fn monitors_lock();
    /// `pthread_mutex_unlock(&obs->audio.monitoring_mutex)`.
    fn monitors_unlock();
    /// `obs->audio.monitors.num`.
    fn monitor_count() -> usize;
    /// `obs->audio.monitors.array[index]`.
    fn monitor_at(index: usize) -> *mut c_void;
    /// Under `monitoring_mutex`, pushes `monitor` only while the current
    /// monitoring device id is exactly `id`.
    fn register_monitor_if_current(monitor: *mut c_void, id: *const c_char) -> bool;
    /// `da_erase_item(obs->audio.monitors, &monitor)`.
    fn unregister_monitor(monitor: *mut c_void);

    /// `obs_source_get_name(source)`.
    fn source_name(source: *mut c_void) -> *const c_char;
    /// `source->info.output_flags`.
    fn source_output_flags(source: *mut c_void) -> u32;
    /// `os_atomic_load_long(&source->activate_refs)`.
    fn source_activate_refs(source: *mut c_void) -> i64;
    /// `source->user_volume`.
    fn source_user_volume(source: *mut c_void) -> f32;
    /// `obs_source_get_settings(source)`.
    fn source_settings(source: *mut c_void) -> *mut c_void;
    /// `obs_data_get_string(settings, "device_id")`.
    fn settings_device_id(settings: *mut c_void) -> *const c_char;
    /// `obs_data_release(settings)`.
    fn release_settings(settings: *mut c_void);
    /// `obs_source_get_ref(source)`.
    fn source_get_ref(source: *mut c_void) -> *mut c_void;
    /// `obs_source_release(source)`.
    fn source_release(source: *mut c_void);
    /// `obs_source_add_audio_capture_callback(source, callback, param)`.
    fn add_capture_callback(source: *mut c_void, callback: CaptureCallback, param: *mut c_void);
    /// `obs_source_remove_audio_capture_callback(source, callback, param)`.
    fn remove_capture_callback(source: *mut c_void, callback: CaptureCallback, param: *mut c_void);

    /// `audio_resampler_create(to, from)`.
    fn resampler_create(to: &resample_info, from: &resample_info) -> *mut c_void;
    /// `audio_resampler_destroy(resampler)`.
    fn resampler_destroy(resampler: *mut c_void);
    /// `audio_resampler_resample(...)`.
    fn resample(
        resampler: *mut c_void,
        output: &mut [*mut u8; MAX_AV_PLANES],
        frames: &mut u32,
        input: &[*const u8; MAX_AV_PLANES],
        in_frames: u32,
    ) -> bool;

    /// `os_gettime_ns()`.
    fn now_ns() -> u64;
    /// `os_sleep_ms(ms)`.
    fn sleep_ms(ms: u32);
    /// `os_task_queue_create()`.
    fn queue_create() -> *mut c_void;
    /// `os_task_queue_destroy(queue)`.
    fn queue_destroy(queue: *mut c_void);
    /// `os_task_queue_queue_task(queue, task, param)`.
    fn queue_task(queue: *mut c_void, task: Task, param: *mut c_void);
    /// `os_task_queue_inside(queue)`.
    fn queue_inside(queue: *mut c_void) -> bool;
}

/// `struct audio_monitor *`: a live allocation of [`Adapter::new_monitor`].
#[derive(Clone, Copy, PartialEq)]
pub struct Monitor(*mut AudioMonitor);
/// `obs_source_t *`.
#[derive(Clone, Copy)]
pub struct Source(*mut c_void);
/// `obs_data_t *`.
#[derive(Clone, Copy)]
pub struct Settings(*mut c_void);
/// The server's buffer for one write to a monitor's stream.
#[derive(Clone, Copy)]
pub struct Write(Monitor, Buffer);
/// `struct sink_event *`: a leaked `Box<SinkEvent>`.
#[derive(Clone, Copy)]
pub struct Event(*mut SinkEvent);
/// `os_task_queue_t *`.
#[derive(Clone, Copy)]
pub struct Queue(*mut c_void);
/// `const pa_server_info *` or `const pa_sink_info *`.
#[derive(Clone, Copy)]
pub struct Info(*const c_void);

/// `struct sink_event`: sink events arrive on the pulse mainloop thread, which
/// must not block; monitors are reset from the queue instead.
struct SinkEvent {
    event: u32,
    idx: u32,
}

impl Monitor {
    fn lock(&self) -> &RawLock {
        // SAFETY: a live monitor; the lock is never written after creation.
        unsafe { &(*self.0).playback_lock }
    }

    fn opening(&self) -> &AtomicU64 {
        // SAFETY: a live monitor; the atomic is shared by every thread.
        unsafe { &(*self.0).opening }
    }

    fn config<R>(self, read: impl FnOnce(&Config) -> R) -> R {
        // SAFETY: a live monitor. Whoever writes the configuration has it to
        // itself (see `pulse_monitor_state`), and `read` calls nothing that
        // could write it.
        read(unsafe { &*(*self.0).config.get() })
    }

    fn set_config<R>(self, write: impl FnOnce(&mut Config) -> R) -> R {
        // SAFETY: a live monitor that nobody else can reach now (see
        // `pulse_monitor_state`); `write` does not reach it another way.
        write(unsafe { &mut *(*self.0).config.get() })
    }

    fn playback<R>(self, run: impl FnOnce(&mut PlaybackState) -> R) -> R {
        // SAFETY: a live monitor whose playback lock this thread holds, or
        // whose capture callback is not registered; `run` does not reach the
        // state another way.
        run(unsafe { &mut *(*self.0).playback.get() })
    }

    fn stream<R>(self, run: impl FnOnce(&Stream) -> R) -> Option<R> {
        self.config(|config| config.stream.as_ref().map(run))
    }
}

/// The host of the monitor's core on libobs `L`. All state is in the monitors
/// and in [`Libobs::sink_events`].
pub struct Adapter<L>(PhantomData<L>);

impl<L: Libobs> Default for Adapter<L> {
    fn default() -> Self {
        Self::new()
    }
}

impl<L: Libobs> Adapter<L> {
    const fn new() -> Self {
        Self(PhantomData)
    }

    fn events() -> &'static SinkEvents {
        L::sink_events()
    }

    fn queue(task: Task, param: *mut c_void) {
        L::queue_task(Self::events().queue.load(Relaxed), task, param);
    }
}

/// The next opening number: one no other opening has.
static OPENINGS: AtomicU64 = AtomicU64::new(1);

/// The bytes of a string C lends, copied.
fn owned(string: *const c_char) -> Option<Vec<u8>> {
    if string.is_null() {
        return None;
    }
    // SAFETY: a NUL-terminated string that is live for this call.
    Some(unsafe { CStr::from_ptr(string) }.to_bytes().to_vec())
}

fn c_opt(bytes: Option<&[u8]>) -> Option<CString> {
    bytes.and_then(|bytes| CString::new(bytes).ok())
}

/// The string a `%s` takes, null for none.
fn c_ptr(string: &Option<CString>) -> *const c_char {
    string
        .as_ref()
        .map_or(ptr::null(), |string| string.as_ptr())
}

/// Exact comparison of two optional C strings, NULL only matching NULL.
fn same_c_str(a: *const c_char, b: *const c_char) -> bool {
    if a.is_null() || b.is_null() {
        return a == b;
    }
    // SAFETY: both are NUL-terminated strings lent for this call.
    unsafe { CStr::from_ptr(a) == CStr::from_ptr(b) }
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

/// Every `pa_*_cb_t` crosses the wrapper as [`Callback`].
macro_rules! callback {
    ($function:expr, $type:ty) => {{
        let function: $type = $function;
        // SAFETY: the wrapper hands the pointer to the libpulse call that
        // takes this very type, and never calls it itself.
        Callback::Some(unsafe { mem::transmute::<$type, unsafe extern "C" fn()>(function) })
    }};
}

type ServerInfoCb = unsafe extern "C" fn(*mut c_void, *const c_void, *mut c_void);
type SinkInfoCb = unsafe extern "C" fn(*mut c_void, *const c_void, c_int, *mut c_void);
type SinkEventCb = unsafe extern "C" fn(*mut c_void, c_uint, u32, *mut c_void);

impl<L: Libobs> Host for Adapter<L> {
    type Monitor = Monitor;
    type Source = Source;
    type Settings = Settings;
    type Playback = Monitor;
    type Write = Write;
    type Event = Event;
    type Queue = Queue;
    type Info = Info;

    fn new_monitor(&mut self) -> Monitor {
        let monitor = Monitor(Box::into_raw(Box::default()));
        self.renumber(monitor);
        monitor
    }

    fn renumber(&mut self, monitor: Monitor) {
        let opening = OPENINGS.fetch_add(1, Relaxed);
        monitor.opening().store(opening, Relaxed);
    }

    fn duplicate_monitor(&mut self, monitor: Monitor) -> Monitor {
        let copy = self.new_monitor();
        self.install_monitor(copy, monitor);
        copy
    }

    /// Moves what `new_monitor` holds, which leaves it empty.
    fn install_monitor(&mut self, monitor: Monitor, new_monitor: Monitor) {
        let config = new_monitor.set_config(mem::take);
        let playback = new_monitor.playback(mem::take);
        monitor.set_config(|old| *old = config);
        monitor.playback(|old| *old = playback);
        monitor
            .opening()
            .store(new_monitor.opening().load(Relaxed), Relaxed);
    }

    fn release_monitor(&mut self, monitor: Monitor) {
        // SAFETY: made by `new_monitor`, and released once by the core.
        drop(unsafe { Box::from_raw(monitor.0) });
    }

    fn mark_ignored(&mut self, monitor: Monitor, source: Option<Source>) {
        monitor.set_config(|config| {
            *config = Config {
                source: source.map_or(ptr::null_mut(), |source| source.0),
                ignore: true,
                ..Config::default()
            };
        });
        monitor.playback(|playback| *playback = PlaybackState::default());
        // `*monitor = (struct audio_monitor){...}` zeroes the opening too.
        monitor.opening().store(0, Relaxed);
    }

    fn source(&mut self, monitor: Monitor) -> Option<Source> {
        let source = monitor.config(|config| config.source);
        (!source.is_null()).then_some(Source(source))
    }

    fn set_source(&mut self, monitor: Monitor, source: Source) {
        monitor.set_config(|config| config.source = source.0);
    }

    fn has_stream(&mut self, monitor: Monitor) -> bool {
        monitor.config(|config| config.stream.is_some())
    }

    /// `stream_unref()` already took it.
    fn set_stream_none(&mut self, monitor: Monitor) {
        drop(monitor.set_config(|config| config.stream.take()));
    }

    fn device(&mut self, monitor: Monitor) -> Option<Vec<u8>> {
        monitor.config(|config| {
            config
                .device
                .as_ref()
                .map(|device| device.as_bytes().to_vec())
        })
    }

    fn set_device(&mut self, monitor: Monitor, id: &[u8]) {
        monitor.set_config(|config| config.device = CString::new(id).ok());
    }

    fn free_device(&mut self, monitor: Monitor) {
        monitor.set_config(|config| config.device = None);
    }

    fn set_default_device(&mut self, monitor: Monitor) {
        let mut id = ptr::null_mut();
        // SAFETY: a local out parameter; the buffer is ours to release.
        unsafe { get_default_id(&mut id) };
        let device = (!id.is_null()).then(|| {
            // SAFETY: the NUL-terminated buffer `get_default_id()` made.
            unsafe { CStr::from_ptr(id) }.to_owned()
        });
        // SAFETY: allocated by bmem, released once.
        unsafe { bfree(id.cast()) };
        monitor.set_config(|config| config.device = device);
    }

    fn attr_tlength(&mut self, monitor: Monitor) -> u32 {
        monitor.playback(|playback| playback.attr.tlength)
    }

    fn grow_buffer_attr(&mut self, monitor: Monitor) {
        monitor.playback(|playback| {
            playback.attr = server_chosen(pulse_monitor::grown_tlength(playback.new_data.len()));
        });
    }

    fn set_buffer_attr(&mut self, monitor: Monitor) {
        let attr = monitor.playback(|playback| playback.attr);
        monitor.stream(|stream| stream.set_buffer_attr(&attr));
    }

    fn bytes_per_frame(&mut self, monitor: Monitor) -> u64 {
        monitor.config(|config| u64::from(config.bytes_per_frame))
    }

    fn samples_per_sec(&mut self, monitor: Monitor) -> u64 {
        monitor.config(|config| u64::from(config.samples_per_sec))
    }

    fn format(&mut self, monitor: Monitor) -> i32 {
        monitor.config(|config| config.format)
    }

    fn set_format(&mut self, monitor: Monitor, format: i32) {
        monitor.set_config(|config| config.format = format);
    }

    fn set_sink_fields(&mut self, monitor: Monitor, sink_idx: u32, rate: u32, channels: u8) {
        monitor.set_config(|config| {
            config.sink_idx = sink_idx;
            config.samples_per_sec = rate;
            config.channels = channels;
        });
    }

    fn set_speakers(&mut self, monitor: Monitor) {
        monitor.set_config(|config| {
            config.speakers = pulse_format::channels_to_speakers(u64::from(config.channels));
        });
    }

    fn set_frame_size(&mut self, monitor: Monitor) {
        monitor.set_config(|config| {
            // SAFETY: a local sample spec.
            let size = unsafe { pa_frame_size(&config.sample_spec()) };
            // At most 32 channels of 4 bytes.
            config.bytes_per_frame = u32::try_from(size).unwrap_or(0);
        });
    }

    fn packets(&mut self, monitor: Monitor) -> u64 {
        monitor.playback(|playback| playback.packets)
    }

    fn frames(&mut self, monitor: Monitor) -> u64 {
        monitor.playback(|playback| playback.frames)
    }

    fn count_packet(&mut self, monitor: Monitor, frames: u32) {
        monitor.playback(|playback| {
            playback.packets = playback.packets.wrapping_add(1);
            playback.frames = playback.frames.wrapping_add(u64::from(frames));
        });
    }

    fn clear_counts(&mut self, monitor: Monitor) {
        monitor.playback(|playback| {
            playback.packets = 0;
            playback.frames = 0;
        });
    }

    fn queued_size(&mut self, monitor: Monitor) -> usize {
        monitor.playback(|playback| playback.new_data.len())
    }

    fn add_rewind(&mut self, monitor: Monitor, rewind: usize) {
        monitor.playback(|playback| playback.rewind = playback.rewind.wrapping_add(rewind));
    }

    fn sink_idx(&mut self, monitor: Monitor) -> u32 {
        monitor.config(|config| config.sink_idx)
    }

    fn ignore(&mut self, monitor: Monitor) -> bool {
        monitor.config(|config| config.ignore)
    }

    fn set_ignore(&mut self, monitor: Monitor, ignore: bool) {
        monitor.set_config(|config| config.ignore = ignore);
    }

    fn opening(&mut self, monitor: Monitor) -> u64 {
        monitor.opening().load(Relaxed)
    }

    fn fallback(&mut self, monitor: Monitor) -> bool {
        monitor.config(|config| config.fallback)
    }

    fn set_fallback(&mut self, monitor: Monitor, fallback: bool) {
        monitor.set_config(|config| config.fallback = fallback);
    }

    fn timing(&mut self, monitor: Monitor) -> Option<Timing> {
        monitor.stream(Stream::timing).flatten()
    }

    fn queued_bytes(
        &mut self,
        write_index: i64,
        read_index: i64,
        played_usec: u64,
        bytes_per_sec: u64,
        unwritten: usize,
    ) -> u64 {
        pulse_format::queued_bytes(
            write_index,
            read_index,
            played_usec,
            bytes_per_sec,
            unwritten,
        )
    }

    fn drop_split(
        &mut self,
        excess_usec: u64,
        bytes_per_sec: u64,
        bytes_per_frame: u64,
        unwritten: usize,
    ) -> DropSplit {
        // `size_t`, as `pulseaudio_monitor_drop()` takes it; a frame is a few
        // dozen bytes.
        let bytes_per_frame = usize::try_from(bytes_per_frame).unwrap_or(usize::MAX);
        pulse_format::drop_split(excess_usec, bytes_per_sec, bytes_per_frame, unwritten)
    }

    fn backlog_excess(
        &mut self,
        monitor: Monitor,
        now_ns: u64,
        queued_usec: u64,
        target_usec: u64,
    ) -> u64 {
        monitor.playback(|playback| playback.backlog.excess(now_ns, queued_usec, target_usec))
    }

    fn now_ns(&mut self) -> u64 {
        L::now_ns()
    }

    fn mul_div(&mut self, num: u64, mul: u64, div: u64) -> u64 {
        obs_util::util_uint64::mul_div64(num, mul, div)
    }

    fn grow(&mut self, queued: usize, tlength: u32) -> bool {
        pulse_monitor::grow(queued, tlength)
    }

    fn uncork(&mut self, queued: usize, tlength: u32) -> bool {
        pulse_monitor::uncork(queued, tlength)
    }

    fn write_more(&mut self, queued: usize) -> bool {
        pulse_monitor::write_more(queued)
    }

    fn write_short(&mut self, asked: usize, queued: usize) -> bool {
        pulse_monitor::write_short(asked, queued)
    }

    fn playback_idle(&mut self, activate_refs: i64) -> bool {
        pulse_monitor::playback_idle(activate_refs)
    }

    fn playback_bytes(&mut self, bytes_per_frame: u64, frames: u32) -> usize {
        pulse_monitor::playback_bytes(bytes_per_frame, frames, true)
    }

    fn needs_volume(&mut self, volume: f32) -> bool {
        pulse_monitor::needs_volume(volume)
    }

    fn sink_result(&mut self, eol: i32) -> SinkResult {
        pulse_monitor::sink_result(eol)
    }

    fn has_device(&mut self, id: Option<&[u8]>) -> bool {
        pulse_monitor::has_device(id)
    }

    fn self_monitor_check(&mut self, output_flags: u32) -> bool {
        pulse_monitor::self_monitor_check(output_flags)
    }

    fn is_default(&mut self, id: Option<&[u8]>) -> bool {
        id.is_some_and(pulse_monitor::is_default)
    }

    fn fallback_sink(&mut self, format: i32, id: Option<&[u8]>) -> bool {
        id.is_some_and(|id| pulse_monitor::fallback(format, id))
    }

    fn sink_named(&mut self, device: Option<&[u8]>) -> bool {
        pulse_monitor::sink_named(device)
    }

    fn format_invalid(&mut self, format: i32) -> bool {
        pulse_monitor::format_invalid(format)
    }

    fn event_queued(&mut self, event: u32) -> bool {
        pulse_monitor::event_queued(event)
    }

    fn context_state_good(&mut self, state: u32) -> bool {
        pulse_monitor::context_good(state)
    }

    fn last_monitor(&mut self, count: usize) -> bool {
        pulse_monitor::last(count)
    }

    fn reset_on_sink_event(
        &mut self,
        event: u32,
        event_idx: u32,
        sink_idx: u32,
        fallback: bool,
    ) -> bool {
        pulse_stream_flags::reset_on_sink_event(event, event_idx, sink_idx, fallback)
    }

    fn sink_format(&mut self, format: i32) -> i32 {
        pulse_format::sink_format(format)
    }

    fn sink_channels(&mut self, channels: u8) -> u8 {
        pulse_format::sink_channels(channels)
    }

    fn stream_is_corked(&mut self, monitor: Monitor) -> i32 {
        monitor.stream(Stream::is_corked).unwrap_or(-1)
    }

    fn stream_failed(&mut self, monitor: Monitor) -> bool {
        monitor.stream(Stream::failed).unwrap_or(false)
    }

    fn stream_cork(&mut self, monitor: Monitor, cork: bool) {
        monitor.stream(|stream| stream.cork(cork));
    }

    fn begin_write(&mut self, monitor: Monitor, queued: usize) -> Option<Write> {
        monitor
            .stream(|stream| stream.begin_write(queued))
            .flatten()
            .map(|buffer| Write(monitor, buffer))
    }

    fn write_bytes(&mut self, write: Write) -> usize {
        write.1.bytes
    }

    fn cancel_write(&mut self, write: Write) {
        write.0.stream(Stream::cancel_write);
    }

    fn write_data(&mut self, write: Write, bytes: usize) {
        let Write(monitor, buffer) = write;
        let rewind = monitor.playback(|playback| {
            // SAFETY: libpulse granted `buffer.bytes` writable bytes, and the
            // core asks for that many or, checked by `write_short()`, for no
            // more than are queued.
            let out = unsafe { std::slice::from_raw_parts_mut(buffer.data, bytes) };
            // It fails only for more than is queued.
            let _ = playback.new_data.read_exact(out);
            mem::take(&mut playback.rewind)
        });
        let offset = i64::try_from(rewind).map_or(0, |rewind| -rewind);
        monitor.stream(|stream| stream.write(buffer.data, bytes, offset));
    }

    /// Nothing was allocated.
    fn free_write(&mut self, _write: Write) {}

    fn deque_pop(&mut self, monitor: Monitor, bytes: usize) {
        monitor.playback(|playback| {
            let bytes = bytes.min(playback.new_data.len());
            playback.new_data.drain(..bytes);
        });
    }

    fn deque_free(&mut self, monitor: Monitor) {
        drop(monitor.playback(|playback| mem::take(&mut playback.new_data)));
    }

    /// The resampled packet lives in the monitor's playback state.
    fn playback_create(&mut self, monitor: Monitor) -> Monitor {
        monitor
    }

    fn playback_destroy(&mut self, _playback: Monitor) {}

    fn playback_lock(&mut self, monitor: Monitor) {
        monitor.lock().lock();
    }

    fn playback_try_lock(&mut self, monitor: Monitor) -> bool {
        monitor.lock().try_lock()
    }

    fn playback_unlock(&mut self, monitor: Monitor) {
        monitor.lock().unlock();
    }

    fn activate_refs(&mut self, source: Source) -> i64 {
        L::source_activate_refs(source.0)
    }

    fn user_volume(&mut self, source: Source) -> f32 {
        L::source_user_volume(source.0)
    }

    fn resample(&mut self, playback: Monitor, audio: &Audio) -> bool {
        let mut input = [ptr::null(); MAX_AV_PLANES];
        for (slot, plane) in input.iter_mut().zip(audio.data) {
            if !plane.is_empty() {
                *slot = plane.as_ptr();
            }
        }
        playback.playback(|playback| {
            playback.resampled = [ptr::null_mut(); MAX_AV_PLANES];
            playback.resampled_frames = 0;
            L::resample(
                playback.resampler,
                &mut playback.resampled,
                &mut playback.resampled_frames,
                &input,
                audio.frames,
            )
        })
    }

    fn playback_frames(&mut self, playback: Monitor) -> u32 {
        playback.playback(|playback| playback.resampled_frames)
    }

    fn playback_volume(&mut self, playback: Monitor, volume: f32) {
        let (format, channels) = playback.config(|config| (config.format, config.channels));
        playback.playback(|playback| {
            // SAFETY: the resampler's own first plane, `resampled_frames` long
            // in this format, which nothing else reads until it is pushed.
            unsafe {
                pulseaudio_monitor_process_volume(
                    format,
                    channels,
                    volume,
                    playback.resampled.as_ptr(),
                    playback.resampled_frames,
                )
            };
        });
    }

    fn playback_push(&mut self, playback: Monitor, bytes: usize) {
        playback.playback(|playback| {
            let plane = playback.resampled[0];
            if plane.is_null() || bytes == 0 {
                return;
            }
            // SAFETY: the interleaved frames the resampler just returned.
            playback
                .new_data
                .extend(unsafe { std::slice::from_raw_parts(plane, bytes) });
        });
    }

    fn get_server_info(&mut self, monitor: Monitor) -> i32 {
        let ret = pulseaudio_get_server_info(
            callback!(server_info_cb::<L>, ServerInfoCb),
            monitor.0.cast(),
        );
        // `int_fast32_t` is already `i64` where glibc widens it.
        #[allow(clippy::useless_conversion)]
        sign(i64::from(ret))
    }

    fn get_sink_info(&mut self, monitor: Monitor, device: Option<&[u8]>) -> i32 {
        let device = c_opt(device);
        let callback = callback!(sink_info_cb::<L>, SinkInfoCb);
        // SAFETY: the name is live for the call, and the monitor until the
        // answer, which the call waits for.
        let ret = unsafe {
            pulseaudio_get_sink_info(
                callback,
                device.as_ref().map_or(ptr::null(), |name| name.as_ptr()),
                monitor.0.cast(),
            )
        };
        // `int_fast32_t` is already `i64` where glibc widens it.
        #[allow(clippy::useless_conversion)]
        sign(i64::from(ret))
    }

    fn find_sink(&mut self, device: Option<&[u8]>) -> Option<u32> {
        let device = c_opt(device);
        let callback = callback!(found_sink_cb, SinkInfoCb);
        let mut found = FoundSink {
            index: INVALID_INDEX,
            answered: false,
        };
        // SAFETY: the name and `found` are live until the answer, which the
        // call waits for.
        let ret = unsafe {
            pulseaudio_get_sink_info(callback, c_ptr(&device), ptr::from_mut(&mut found).cast())
        };
        (ret >= 0 && found.answered).then_some(found.index)
    }

    fn server_name(&mut self, info: Info) -> Option<Vec<u8>> {
        // SAFETY: the server info libpulse lends to this callback.
        owned(unsafe { (*info.0.cast::<pa_server_info>()).server_name })
    }

    fn server_version(&mut self, info: Info) -> Option<Vec<u8>> {
        // SAFETY: the server info libpulse lends to this callback.
        owned(unsafe { (*info.0.cast::<pa_server_info>()).server_version })
    }

    fn sink_info_format(&mut self, info: Info) -> i32 {
        // SAFETY: the sink info libpulse lends to this callback.
        unsafe { (*info.0.cast::<pa_sink_info>()).sample_spec.format }
    }

    fn sink_info_rate(&mut self, info: Info) -> u32 {
        // SAFETY: the sink info libpulse lends to this callback.
        unsafe { (*info.0.cast::<pa_sink_info>()).sample_spec.rate }
    }

    fn sink_info_channels(&mut self, info: Info) -> u8 {
        // SAFETY: the sink info libpulse lends to this callback.
        unsafe { (*info.0.cast::<pa_sink_info>()).sample_spec.channels }
    }

    fn sink_info_index(&mut self, info: Info) -> u32 {
        // SAFETY: the sink info libpulse lends to this callback.
        unsafe { (*info.0.cast::<pa_sink_info>()).index }
    }

    fn sample_format_name(&mut self, format: i32) -> Option<Vec<u8>> {
        // SAFETY: a static string, or null for a format it does not know.
        owned(unsafe { pa_sample_format_to_string(format) })
    }

    /// The lock is made with the monitor.
    fn init_mutex(&mut self, _monitor: Monitor) {}

    fn monitoring_device_id(&mut self) -> Option<Vec<u8>> {
        let id = L::copy_monitoring_device_id();
        let copy = owned(id);
        L::free_monitoring_device_id(id);
        copy
    }

    fn device_id_is_current(&mut self, id: Option<&[u8]>) -> bool {
        with_c_id(id, L::device_id_is_current)
    }

    fn source_output_flags(&mut self, source: Source) -> u32 {
        L::source_output_flags(source.0)
    }

    fn source_settings(&mut self, source: Source) -> Settings {
        Settings(L::source_settings(source.0))
    }

    fn settings_device_id(&mut self, settings: Settings) -> Option<Vec<u8>> {
        owned(L::settings_device_id(settings.0))
    }

    fn release_settings(&mut self, settings: Settings) {
        L::release_settings(settings.0);
    }

    fn source_get_ref(&mut self, source: Source) -> Option<Source> {
        let source = L::source_get_ref(source.0);
        (!source.is_null()).then_some(Source(source))
    }

    fn source_release(&mut self, source: Source) {
        L::source_release(source.0);
    }

    fn note_reset(&mut self, monitor: Monitor, opening: u64, source: Source) {
        let reset = NotedReset {
            monitor: monitor.0.cast(),
            opening,
            source: source.0,
        };
        Self::events()
            .resets
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push(reset);
    }

    fn take_resets(&mut self) -> Vec<(Monitor, u64, Source)> {
        let resets = mem::take(
            &mut *Self::events()
                .resets
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner),
        );
        resets
            .into_iter()
            .map(|reset| {
                (
                    Monitor(reset.monitor.cast()),
                    reset.opening,
                    Source(reset.source),
                )
            })
            .collect()
    }

    fn devices_match(&mut self, id1: Option<&[u8]>, id2: Option<&[u8]>) -> bool {
        let (id1, id2) = (c_opt(id1), c_opt(id2));
        let raw = |id: &Option<CString>| id.as_ref().map_or(ptr::null(), |id| id.as_ptr());
        // SAFETY: two NUL-terminated strings, or null.
        unsafe { pulse_context::devices_match(raw(&id1), raw(&id2)) }
    }

    fn init_context(&mut self) {
        pulseaudio_init();
    }

    fn sample_spec_valid(&mut self, monitor: Monitor) -> bool {
        let spec = monitor.config(Config::sample_spec);
        // SAFETY: a local sample spec.
        unsafe { pa_sample_spec_valid(&spec) != 0 }
    }

    fn create_resampler(&mut self, monitor: Monitor) -> bool {
        // SAFETY: the audio output's own description, live as long as it is;
        // NULL without an audio output, where the C dereferences it.
        let Some(info) = (unsafe { L::audio_output_info().as_ref() }) else {
            return false;
        };
        let from = resample_info {
            samples_per_sec: info.samples_per_sec,
            format: FORMAT_FLOAT_PLANAR,
            speakers: info.speakers,
        };
        let to = monitor.config(|config| resample_info {
            samples_per_sec: config.samples_per_sec,
            format: pulse_format::to_obs_audio_format(config.format) as c_int,
            speakers: pulse_format::channels_to_speakers(u64::from(config.channels)) as c_int,
        });
        let resampler = L::resampler_create(&to, &from);
        monitor.playback(|playback| playback.resampler = resampler);
        !resampler.is_null()
    }

    fn destroy_resampler(&mut self, monitor: Monitor) {
        let resampler =
            monitor.playback(|playback| mem::replace(&mut playback.resampler, ptr::null_mut()));
        L::resampler_destroy(resampler);
    }

    fn create_stream(&mut self, monitor: Monitor) -> bool {
        let (source, spec, speakers) =
            monitor.config(|config| (config.source, config.sample_spec(), config.speakers));
        let map = pulseaudio_channel_map(speakers);
        // The C hands libpulse the NULL name of a source without one, which
        // refuses to make a stream; so does this.
        let name = L::source_name(source);
        if name.is_null() {
            return false;
        }
        // SAFETY: the source's own name, which libpulse copies.
        let stream = Stream::new(unsafe { CStr::from_ptr(name) }, &spec, &map);
        monitor.set_config(|config| config.stream = stream);
        self.has_stream(monitor)
    }

    fn prepare_attr(&mut self, monitor: Monitor) {
        let spec = monitor.config(Config::sample_spec);
        // SAFETY: a local sample spec.
        let tlength = unsafe { pa_usec_to_bytes(pulse_monitor::tlength_usec(), &spec) };
        // The C's cast.
        #[allow(clippy::cast_possible_truncation)]
        let attr = server_chosen(tlength as u32);
        monitor.playback(|playback| playback.attr = attr);
    }

    fn unref_context(&mut self) {
        pulseaudio_unref();
    }

    fn context_lock(&mut self) {
        pulseaudio_lock();
    }

    fn context_unlock(&mut self) {
        pulseaudio_unlock();
    }

    fn context_signal(&mut self) {
        pulseaudio_signal(0);
    }

    fn context_good(&mut self) -> bool {
        pulseaudio_context_good()
    }

    fn set_failed_callback(&mut self) {
        pulseaudio_set_context_failed_callback(Some(context_failed_cb::<L>));
    }

    fn subscribe_sinks(&mut self) {
        pulseaudio_subscribe_sinks(callback!(sink_event_cb::<L>, SinkEventCb), ptr::null_mut());
    }

    fn stream_disconnect(&mut self, monitor: Monitor) -> bool {
        monitor.set_config(|config| config.stream.as_mut().is_some_and(Stream::disconnect))
    }

    fn stream_disconnect_when_ready(&mut self, monitor: Monitor) {
        monitor.set_config(|config| {
            if let Some(stream) = &mut config.stream {
                stream.disconnect_when_ready();
            }
        });
    }

    fn stream_clear_write_callback(&mut self, monitor: Monitor) {
        monitor.set_config(|config| {
            if let Some(stream) = &mut config.stream {
                stream.clear_write_callback();
            }
        });
    }

    fn stream_unref(&mut self, monitor: Monitor) {
        drop(monitor.set_config(|config| config.stream.take()));
    }

    fn stream_context_state(&mut self, monitor: Monitor) -> Option<u32> {
        monitor.stream(Stream::context_state).flatten()
    }

    fn connect_playback(
        &mut self,
        monitor: Monitor,
        device: Option<&[u8]>,
        fallback: bool,
        id: Option<&[u8]>,
    ) -> i32 {
        let device = c_opt(device);
        let flags = pulse_monitor::open_flags(fallback, id);
        let attr = monitor.playback(|playback| playback.attr);
        monitor
            .stream(|stream| stream.connect(device.as_deref(), &attr, flags))
            .unwrap_or(-1)
    }

    fn sink_lock(&mut self) {
        Self::events().lock.lock();
    }

    fn sink_unlock(&mut self) {
        Self::events().lock.unlock();
    }

    fn has_queue(&mut self) -> bool {
        !Self::events().queue.load(Relaxed).is_null()
    }

    fn create_queue(&mut self) {
        pulseaudio_set_abandoned_callback(Some(on_retiring_queue::<L>));
        Self::events().queue.store(L::queue_create(), Relaxed);
    }

    fn take_queue(&mut self) -> Option<Queue> {
        let queue = Self::events().queue.swap(ptr::null_mut(), Relaxed);
        (!queue.is_null()).then_some(Queue(queue))
    }

    /// Destroying the queue joins its task. A task that waits for a server
    /// that does not answer (a reopen's sink lookup) gives its request up, so
    /// that the last monitor's stop does not wait for the server (#7981).
    /// The monitor is gone already: what the task opens it closes again.
    fn destroy_queue(&mut self, queue: Option<Queue>) {
        let Some(Queue(queue)) = queue else {
            L::queue_destroy(ptr::null_mut());
            return;
        };
        let retiring = &Self::events().retiring;
        retiring
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push(queue.expose_provenance());

        pulseaudio_wake_waiters();
        L::queue_destroy(queue);

        let mut list = retiring
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(index) = list.iter().position(|&q| q == queue.addr()) {
            list.swap_remove(index);
        }
    }

    fn event_new(&mut self, event: u32, idx: u32) -> Event {
        Event(Box::into_raw(Box::new(SinkEvent { event, idx })))
    }

    fn event_type(&mut self, event: Event) -> u32 {
        // SAFETY: a live event, freed by `free_event`.
        unsafe { (*event.0).event }
    }

    fn event_index(&mut self, event: Event) -> u32 {
        // SAFETY: a live event, freed by `free_event`.
        unsafe { (*event.0).idx }
    }

    fn free_event(&mut self, event: Event) {
        // SAFETY: made by `event_new`, and released once by its task.
        drop(unsafe { Box::from_raw(event.0) });
    }

    fn queue_sink_event(&mut self, event: Event) {
        Self::queue(sink_event_task::<L>, event.0.cast());
    }

    fn queue_server_lost(&mut self) {
        Self::queue(server_lost_task::<L>, ptr::null_mut());
    }

    fn server_lost_queued(&mut self) -> bool {
        Self::events().server_lost_queued.load(Relaxed)
    }

    fn set_server_lost_queued(&mut self, queued: bool) {
        Self::events().server_lost_queued.store(queued, Relaxed);
    }

    fn server_lost_delay(&mut self) -> u32 {
        Self::events().server_lost_delay_ms.load(Relaxed)
    }

    fn set_server_lost_delay(&mut self, delay_ms: u32) {
        Self::events().server_lost_delay_ms.store(delay_ms, Relaxed);
    }

    fn queue_stream_lost(&mut self) {
        Self::queue(stream_lost_task::<L>, ptr::null_mut());
    }

    fn stream_lost_retry(&mut self) -> u64 {
        Self::events().stream_lost_retry_ns.load(Relaxed)
    }

    fn set_stream_lost_retry(&mut self, retry_ns: u64) {
        Self::events().stream_lost_retry_ns.store(retry_ns, Relaxed);
    }

    fn sleep_ms(&mut self, ms: u32) {
        L::sleep_ms(ms);
    }

    fn reset_audio_monitoring(&mut self) {
        L::reset_audio_monitoring();
    }

    fn monitors_lock(&mut self) {
        L::monitors_lock();
    }

    fn monitors_unlock(&mut self) {
        L::monitors_unlock();
    }

    fn monitor_count(&mut self) -> usize {
        L::monitor_count()
    }

    fn monitor_at(&mut self, index: usize) -> Monitor {
        Monitor(L::monitor_at(index).cast())
    }

    fn register_monitor_if_current(&mut self, monitor: Monitor, id: Option<&[u8]>) -> bool {
        with_c_id(id, |id| {
            L::register_monitor_if_current(monitor.0.cast(), id)
        })
    }

    fn unregister_monitor(&mut self, monitor: Monitor) {
        L::unregister_monitor(monitor.0.cast());
    }

    fn add_capture_callback(&mut self, monitor: Monitor) {
        let source = monitor.config(|config| config.source);
        L::add_capture_callback(source, audio_playback_cb::<L>, monitor.0.cast());
    }

    fn remove_capture_callback(&mut self, monitor: Monitor) {
        let source = monitor.config(|config| config.source);
        L::remove_capture_callback(source, audio_playback_cb::<L>, monitor.0.cast());
    }

    fn log_server(&mut self, name: Option<&[u8]>, version: Option<&[u8]>) {
        let name = c_opt(name);
        let version = c_opt(version);
        // SAFETY: the C format with the arguments it takes, live for the call.
        unsafe {
            L::BLOG(
                LOG_INFO,
                c"pulse-am: Server name: '%s %s'".as_ptr(),
                c_ptr(&name),
                c_ptr(&version),
            )
        };
    }

    fn log_sink_format(&mut self, format: Option<&[u8]>, rate: u32, channels: u8) {
        let format = c_opt(format);
        // SAFETY: the C format with the arguments it takes, live for the call.
        unsafe {
            L::BLOG(
                LOG_INFO,
                c"pulse-am: Audio format: %s, %u Hz, %u channels".as_ptr(),
                c_ptr(&format),
                rate,
                c_int::from(channels),
            )
        };
    }

    fn log_format_unsupported(&mut self, from: Option<&[u8]>, to: Option<&[u8]>) {
        let from = c_opt(from);
        let to = c_opt(to);
        // SAFETY: the C format with the arguments it takes, live for the call.
        unsafe {
            L::BLOG(
                LOG_INFO,
                c"pulse-am: Sample format %s not supported by OBS,using %s instead for recording"
                    .as_ptr(),
                c_ptr(&from),
                c_ptr(&to),
            )
        };
    }

    fn log_channels_unsupported(&mut self, from: u8, to: u8) {
        // SAFETY: the C format with the arguments it takes, live for the call.
        unsafe {
            L::BLOG(
                LOG_INFO,
                c"pulse-am: %u channels not supported by OBS,using %u instead for recording"
                    .as_ptr(),
                c_int::from(from),
                c_int::from(to),
            )
        };
    }

    fn log_dropped(&mut self, device: Option<&[u8]>, behind_ms: u64, dropped_ms: u64) {
        let device = c_opt(device);
        // SAFETY: the C format with the arguments it takes, live for the call.
        unsafe {
            L::BLOG(
                LOG_INFO,
                c"pulse-am: Monitoring in '%s' was %lu ms behind; dropped %lu ms to catch up"
                    .as_ptr(),
                c_ptr(&device),
                behind_ms as c_ulong,
                dropped_ms as c_ulong,
            )
        };
    }

    fn log_stopped(&mut self, device: Option<&[u8]>) {
        let device = c_opt(device);
        // SAFETY: the C format with the arguments it takes, live for the call.
        unsafe {
            L::BLOG(
                LOG_INFO,
                c"pulse-am: Stopped Monitoring in '%s'".as_ptr(),
                c_ptr(&device),
            )
        };
    }

    fn log_counts(&mut self, packets: u64, frames: u64) {
        // SAFETY: the C format with the arguments it takes, live for the call.
        unsafe {
            L::BLOG(
                LOG_INFO,
                c"pulse-am: Got %lu packets with %lu frames".as_ptr(),
                packets as c_ulong,
                frames as c_ulong,
            )
        };
    }

    fn log_feedback(&mut self, device: Option<&[u8]>) {
        let device = c_opt(device);
        // SAFETY: the C format with the arguments it takes, live for the call.
        unsafe {
            L::BLOG(
                LOG_INFO,
                c"pulse-am: Prevented feedback-loop in '%s'".as_ptr(),
                c_ptr(&device),
            )
        };
    }

    fn log_no_server_info(&mut self) {
        // SAFETY: the C format with the arguments it takes, live for the call.
        unsafe { L::BLOG(LOG_ERROR, c"pulse-am: Unable to get server info !".as_ptr()) };
    }

    fn log_no_sink_info(&mut self) {
        // SAFETY: the C format with the arguments it takes, live for the call.
        unsafe { L::BLOG(LOG_ERROR, c"pulse-am: Unable to get sink info !".as_ptr()) };
    }

    fn log_fallback(&mut self, device: Option<&[u8]>) {
        let device = c_opt(device);
        // SAFETY: the C format with the arguments it takes, live for the call.
        unsafe {
            L::BLOG(LOG_WARNING, c"pulse-am: '%s' is not available, monitoring on the default device until it returns".as_ptr(), c_ptr(&device))
        };
    }

    fn log_invalid_source_info(&mut self) {
        // SAFETY: the C format with the arguments it takes, live for the call.
        unsafe {
            L::BLOG(
                LOG_ERROR,
                c"pulse-am: An error occurred while getting the source info!".as_ptr(),
            )
        };
    }

    fn log_invalid_spec(&mut self) {
        // SAFETY: the C format with the arguments it takes, live for the call.
        unsafe { L::BLOG(LOG_ERROR, c"pulse-am: Sample spec is not valid".as_ptr()) };
    }

    fn log_resampler_failed(&mut self, func: &[u8]) {
        let func = c_opt(Some(func));
        // SAFETY: the C format with the arguments it takes, live for the call.
        unsafe {
            L::BLOG(
                LOG_WARNING,
                c"pulse-am: %s: %s".as_ptr(),
                c_ptr(&func),
                c"Failed to create resampler".as_ptr(),
            )
        };
    }

    fn log_no_stream(&mut self) {
        // SAFETY: the C format with the arguments it takes, live for the call.
        unsafe { L::BLOG(LOG_ERROR, c"pulse-am: Unable to create stream".as_ptr()) };
    }

    fn log_no_connect(&mut self) {
        // SAFETY: the C format with the arguments it takes, live for the call.
        unsafe { L::BLOG(LOG_ERROR, c"pulse-am: Unable to connect to stream".as_ptr()) };
    }

    fn log_started(&mut self, device: Option<&[u8]>, fallback: bool) {
        let device = c_opt(device);
        let end = if fallback { c" (fallback)" } else { c"" };
        // SAFETY: the C format with the arguments it takes, live for the call.
        unsafe {
            L::BLOG(
                LOG_INFO,
                c"pulse-am: Started Monitoring in '%s'%s".as_ptr(),
                c_ptr(&device),
                end.as_ptr(),
            )
        };
    }

    fn log_server_lost(&mut self) {
        // SAFETY: the C format with the arguments it takes, live for the call.
        unsafe {
            L::BLOG(
                LOG_INFO,
                c"pulse-am: Lost the connection to the sound server, reconnecting monitoring"
                    .as_ptr(),
            )
        };
    }

    fn log_stream_lost(&mut self, device: Option<&[u8]>) {
        let device = c_opt(device);
        // SAFETY: the C format with the arguments it takes, live for the call.
        unsafe {
            L::BLOG(
                LOG_INFO,
                c"pulse-am: The monitoring stream on '%s' failed, opening it again".as_ptr(),
                c_ptr(&device),
            )
        };
    }
}

/// The buffer attributes the monitor asks for: a target length, and the
/// server's own choice for the rest.
fn server_chosen(tlength: u32) -> pa_buffer_attr {
    pa_buffer_attr {
        maxlength: u32::MAX,
        tlength,
        prebuf: u32::MAX,
        minreq: u32::MAX,
        fragsize: u32::MAX,
    }
}

/// The wrapper's result, of which the core reads the sign.
fn sign(ret: i64) -> i32 {
    i32::from(ret > 0) - i32::from(ret < 0)
}

fn info(info: *const c_void) -> Option<Info> {
    (!info.is_null()).then_some(Info(info))
}

unsafe extern "C" fn context_failed_cb<L: Libobs>() {
    core::on_context_failed(&mut Adapter::<L>::new());
}

unsafe extern "C" fn sink_event_cb<L: Libobs>(
    _context: *mut c_void,
    event: c_uint,
    index: u32,
    _userdata: *mut c_void,
) {
    core::on_sink_event(&mut Adapter::<L>::new(), event, index);
}

unsafe extern "C" fn server_info_cb<L: Libobs>(
    _context: *mut c_void,
    server: *const c_void,
    _userdata: *mut c_void,
) {
    core::server_info(&mut Adapter::<L>::new(), info(server));
}

unsafe extern "C" fn sink_info_cb<L: Libobs>(
    _context: *mut c_void,
    sink: *const c_void,
    eol: c_int,
    userdata: *mut c_void,
) {
    let monitor = Monitor(userdata.cast());
    core::sink_info(&mut Adapter::<L>::new(), monitor, info(sink), eol);
}

struct FoundSink {
    index: u32,
    answered: bool,
}

/// `PA_ERR_NOENTITY` of `pulse/def.h`.
const ERR_NOENTITY: c_int = 5;

/// The answer to [`Adapter::find_sink`]; `found` is its local.
unsafe extern "C" fn found_sink_cb(
    context: *mut c_void,
    sink: *const c_void,
    eol: c_int,
    found: *mut c_void,
) {
    // SAFETY: `find_sink` keeps it live while it waits, and reads it after.
    let found = unsafe { &mut *found.cast::<FoundSink>() };
    if eol == 0 && !sink.is_null() {
        // SAFETY: the sink info libpulse lends to this callback.
        found.index = unsafe { (*sink.cast::<pa_sink_info>()).index };
        found.answered = true;
    } else if eol < 0 {
        // Any other error, a timeout for one, says nothing about the sink.
        // SAFETY: libpulse passes its live context.
        found.answered = unsafe { pa_context_errno(context.cast()) } == ERR_NOENTITY;
    }
    pulseaudio_signal(0);
}

unsafe extern "C" fn audio_playback_cb<L: Libobs>(
    param: *mut c_void,
    source: *mut c_void,
    audio: *const AudioData,
    _muted: bool,
) {
    // SAFETY: the packet libobs lends to this call.
    let Some(packet) = (unsafe { audio.as_ref() }) else {
        return;
    };
    let bytes = usize::try_from(packet.frames).unwrap_or(0) * size_of::<f32>();
    let data = packet.data.map(|plane| {
        if plane.is_null() {
            &[][..]
        } else {
            // SAFETY: a source's audio is planar float, `frames` per plane.
            unsafe { std::slice::from_raw_parts(plane, bytes) }
        }
    });
    let audio = Audio {
        data,
        frames: packet.frames,
    };
    core::on_audio_playback(
        &mut Adapter::<L>::new(),
        Monitor(param.cast()),
        Source(source),
        &audio,
    );
}

unsafe extern "C" fn sink_event_task<L: Libobs>(event: *mut c_void) {
    core::handle_sink_event(&mut Adapter::<L>::new(), Event(event.cast()));
}

unsafe extern "C" fn server_lost_task<L: Libobs>(_param: *mut c_void) {
    core::handle_server_lost(&mut Adapter::<L>::new());
}

unsafe extern "C" fn stream_lost_task<L: Libobs>(_param: *mut c_void) {
    core::handle_stream_lost(&mut Adapter::<L>::new());
}

/// `audio_monitor_create()` on libobs `L`.
///
/// # Safety
///
/// `source` is an `obs_source_t *` that outlives the monitor.
pub unsafe fn create<L: Libobs>(source: *mut c_void) -> *mut c_void {
    core::create(&mut Adapter::<L>::new(), Source(source))
        .map_or(ptr::null_mut(), |monitor| monitor.0.cast())
}

/// `audio_monitor_reset()` on libobs `L`.
///
/// # Safety
///
/// `monitor` came from [`create`] with the same `L`, is not destroyed, and
/// the caller holds the monitors' lock.
pub unsafe fn reset<L: Libobs>(monitor: *mut c_void) {
    core::reset(&mut Adapter::<L>::new(), Monitor(monitor.cast()));
}

/// `audio_monitor_reset_finish()` on libobs `L`: opens the monitors [`reset`]
/// noted again.
///
/// # Safety
///
/// The caller does not hold the monitors' lock, or holds it knowing that the
/// reopen waits for the server with it.
pub unsafe fn reset_finish<L: Libobs>() {
    core::reset_finish(&mut Adapter::<L>::new());
}

/// `audio_monitor_destroy()` on libobs `L`.
///
/// # Safety
///
/// `monitor` is null, or came from [`create`] with the same `L` and is not
/// used again.
pub unsafe fn destroy<L: Libobs>(monitor: *mut c_void) {
    let monitor = (!monitor.is_null()).then(|| Monitor(monitor.cast()));
    core::destroy(&mut Adapter::<L>::new(), monitor);
}

/// `pulse_out_on_retiring_queue()`, asked with the mainloop locked: whether
/// this thread is the task of a queue that is being destroyed.
extern "C" fn on_retiring_queue<L: Libobs>() -> bool {
    L::sink_events()
        .retiring
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .iter()
        .any(|&queue| L::queue_inside(ptr::with_exposed_provenance_mut(queue)))
}

/// libobs itself, and the C names it calls.
#[cfg(feature = "libobs-adapters")]
mod live {
    use super::{CaptureCallback, Libobs, SinkEvents, Task, same_c_str};
    use std::ffi::{c_char, c_int, c_long, c_void};
    use std::ptr;

    use obs_media_io::ffi::audio_io::{audio_output_get_info, audio_output_info, resample_info};
    use obs_media_io::ffi::audio_resampler::{
        audio_resampler_create, audio_resampler_destroy, audio_resampler_resample,
    };
    use obs_util::ffi::bmem::{bfree, bmalloc};
    use obs_util::ffi::task::{
        os_task_queue_create, os_task_queue_destroy, os_task_queue_inside, os_task_queue_queue_task,
    };

    use crate::pulse_output::MAX_AV_PLANES;

    unsafe extern "C" {
        fn blog(level: c_int, format: *const c_char, ...);
        fn os_gettime_ns() -> u64;
        fn os_sleep_ms(ms: u32);

        fn obs_get_audio() -> *mut c_void;
        fn obs_get_audio_monitoring_device(name: *mut *const c_char, id: *mut *const c_char);
        fn obs_reset_audio_monitoring();
        fn obs_source_get_name(source: *const c_void) -> *const c_char;
        fn obs_source_get_settings(source: *const c_void) -> *mut c_void;
        fn obs_source_get_ref(source: *mut c_void) -> *mut c_void;
        fn obs_source_release(source: *mut c_void);
        fn obs_source_add_audio_capture_callback(
            source: *mut c_void,
            callback: CaptureCallback,
            param: *mut c_void,
        );
        fn obs_source_remove_audio_capture_callback(
            source: *mut c_void,
            callback: CaptureCallback,
            param: *mut c_void,
        );
        fn obs_data_get_string(data: *mut c_void, name: *const c_char) -> *const c_char;
        fn obs_data_release(data: *mut c_void);

        // obs-audio-monitoring-device-fields.c.h
        fn obs_audio_monitoring_device_lock();
        fn obs_audio_monitoring_device_unlock();
        fn obs_audio_monitoring_device_monitor_count() -> usize;
        fn obs_audio_monitoring_device_monitor_at(index: usize) -> *mut c_void;
        fn obs_audio_monitoring_device_register_monitor(monitor: *mut c_void);
        fn obs_audio_monitoring_device_unregister_monitor(monitor: *mut c_void);
        fn obs_audio_monitoring_device_output_flags(source: *const c_void) -> u32;
        // obs-source-showing-active-fields.c.h
        fn obs_source_activate_refs_field(source: *const c_void) -> *const c_long;
        // obs-source-audio-settings-seam.c.h
        fn obs_source_audio_settings_seam_get_user_volume(source: *const c_void) -> f32;
    }

    static SINK_EVENTS: SinkEvents = SinkEvents::new();

    pub(super) struct Live;

    // SAFETY: every method is the libobs call or field it names. The core
    // passes the pointers libobs gave it, while libobs keeps them alive.
    unsafe impl Libobs for Live {
        fn sink_events() -> &'static SinkEvents {
            &SINK_EVENTS
        }

        const BLOG: unsafe extern "C" fn(level: c_int, format: *const c_char, ...) = blog;

        fn copy_monitoring_device_id() -> *mut c_char {
            // SAFETY: the monitoring lock keeps the device id alive while it
            // is copied; the copy is released by `free_monitoring_device_id`.
            unsafe {
                obs_audio_monitoring_device_lock();
                let mut id = ptr::null();
                obs_get_audio_monitoring_device(ptr::null_mut(), &mut id);
                let copy = if id.is_null() {
                    ptr::null_mut()
                } else {
                    let len = std::ffi::CStr::from_ptr(id).to_bytes_with_nul().len();
                    let copy = bmalloc(len).cast::<c_char>();
                    ptr::copy_nonoverlapping(id, copy, len);
                    copy
                };
                obs_audio_monitoring_device_unlock();
                copy
            }
        }

        fn free_monitoring_device_id(id: *mut c_char) {
            // SAFETY: a copy from `copy_monitoring_device_id`, or NULL.
            unsafe { bfree(id.cast()) };
        }

        fn device_id_is_current(id: *const c_char) -> bool {
            // SAFETY: the monitoring lock guards the current device id while
            // it is compared; `id` is a snapshot owned by the core.
            unsafe {
                obs_audio_monitoring_device_lock();
                let mut current = ptr::null();
                obs_get_audio_monitoring_device(ptr::null_mut(), &mut current);
                let same = same_c_str(id, current);
                obs_audio_monitoring_device_unlock();
                same
            }
        }

        fn audio_output_info() -> *const audio_output_info {
            // SAFETY: the audio output of the running core, or NULL.
            unsafe { audio_output_get_info(obs_get_audio()) }
        }

        fn reset_audio_monitoring() {
            // SAFETY: the core is running; the monitors' lock is not held.
            unsafe { obs_reset_audio_monitoring() };
        }

        fn monitors_lock() {
            // SAFETY: the core pairs it with `monitors_unlock`.
            unsafe { obs_audio_monitoring_device_lock() };
        }

        fn monitors_unlock() {
            // SAFETY: held by this thread.
            unsafe { obs_audio_monitoring_device_unlock() };
        }

        fn monitor_count() -> usize {
            // SAFETY: with the monitors' lock held.
            unsafe { obs_audio_monitoring_device_monitor_count() }
        }

        fn monitor_at(index: usize) -> *mut c_void {
            // SAFETY: with the monitors' lock held; the core checked the count.
            unsafe { obs_audio_monitoring_device_monitor_at(index) }
        }

        fn register_monitor_if_current(monitor: *mut c_void, id: *const c_char) -> bool {
            // SAFETY: the monitoring lock serializes the comparison and push;
            // `id` is a snapshot owned by the core.
            unsafe {
                obs_audio_monitoring_device_lock();
                let mut current = ptr::null();
                obs_get_audio_monitoring_device(ptr::null_mut(), &mut current);
                let same = same_c_str(id, current);
                if same {
                    obs_audio_monitoring_device_register_monitor(monitor);
                }
                obs_audio_monitoring_device_unlock();
                same
            }
        }

        fn unregister_monitor(monitor: *mut c_void) {
            // SAFETY: with the monitors' lock held.
            unsafe { obs_audio_monitoring_device_unregister_monitor(monitor) };
        }

        fn source_name(source: *mut c_void) -> *const c_char {
            // SAFETY: a live source.
            unsafe { obs_source_get_name(source) }
        }

        fn source_output_flags(source: *mut c_void) -> u32 {
            // SAFETY: a live source.
            unsafe { obs_audio_monitoring_device_output_flags(source) }
        }

        fn source_activate_refs(source: *mut c_void) -> i64 {
            // SAFETY: a live source's counter, which C only accesses
            // atomically (`os_atomic_*`).
            let refs = unsafe {
                std::sync::atomic::AtomicIsize::from_ptr(
                    obs_source_activate_refs_field(source)
                        .cast::<isize>()
                        .cast_mut(),
                )
                .load(std::sync::atomic::Ordering::SeqCst)
            };
            refs as i64
        }

        fn source_user_volume(source: *mut c_void) -> f32 {
            // SAFETY: a live source. Read without its lock, as in the C.
            unsafe { obs_source_audio_settings_seam_get_user_volume(source) }
        }

        fn source_settings(source: *mut c_void) -> *mut c_void {
            // SAFETY: a live source; the reference is released below.
            unsafe { obs_source_get_settings(source) }
        }

        fn settings_device_id(settings: *mut c_void) -> *const c_char {
            // SAFETY: the settings `source_settings` returned, or NULL.
            unsafe { obs_data_get_string(settings, c"device_id".as_ptr()) }
        }

        fn release_settings(settings: *mut c_void) {
            // SAFETY: released once.
            unsafe { obs_data_release(settings) };
        }

        fn source_get_ref(source: *mut c_void) -> *mut c_void {
            // SAFETY: a source libobs has not freed yet: a listed monitor's,
            // with the monitors' lock held. NULL once its last reference is
            // gone.
            unsafe { obs_source_get_ref(source) }
        }

        fn source_release(source: *mut c_void) {
            // SAFETY: a reference `source_get_ref` took, released once.
            unsafe { obs_source_release(source) };
        }

        fn add_capture_callback(
            source: *mut c_void,
            callback: CaptureCallback,
            param: *mut c_void,
        ) {
            // SAFETY: a live source; the monitor outlives the registration.
            unsafe { obs_source_add_audio_capture_callback(source, callback, param) };
        }

        fn remove_capture_callback(
            source: *mut c_void,
            callback: CaptureCallback,
            param: *mut c_void,
        ) {
            // SAFETY: a live source; waits for a running callback.
            unsafe { obs_source_remove_audio_capture_callback(source, callback, param) };
        }

        fn resampler_create(to: &resample_info, from: &resample_info) -> *mut c_void {
            // SAFETY: two live descriptions.
            unsafe { audio_resampler_create(to, from) }.cast()
        }

        fn resampler_destroy(resampler: *mut c_void) {
            // SAFETY: NULL, or from `resampler_create` and destroyed once.
            unsafe { audio_resampler_destroy(resampler.cast()) };
        }

        fn resample(
            resampler: *mut c_void,
            output: &mut [*mut u8; MAX_AV_PLANES],
            frames: &mut u32,
            input: &[*const u8; MAX_AV_PLANES],
            in_frames: u32,
        ) -> bool {
            let mut ts_offset = 0;
            // SAFETY: the monitor's own resampler, under its playback lock,
            // with `in_frames` frames in every plane of the input layout.
            unsafe {
                audio_resampler_resample(
                    resampler.cast(),
                    output.as_mut_ptr(),
                    frames,
                    &mut ts_offset,
                    input.as_ptr(),
                    in_frames,
                )
            }
        }

        fn now_ns() -> u64 {
            // SAFETY: no arguments, no preconditions.
            unsafe { os_gettime_ns() }
        }

        fn sleep_ms(ms: u32) {
            // SAFETY: no preconditions.
            unsafe { os_sleep_ms(ms) };
        }

        fn queue_create() -> *mut c_void {
            // SAFETY: no preconditions.
            unsafe { os_task_queue_create() }.cast()
        }

        fn queue_destroy(queue: *mut c_void) {
            // SAFETY: NULL, or from `queue_create` and destroyed once.
            unsafe { os_task_queue_destroy(queue.cast()) };
        }

        fn queue_task(queue: *mut c_void, task: Task, param: *mut c_void) {
            // SAFETY: a live queue; the task owns its parameter.
            unsafe { os_task_queue_queue_task(queue.cast(), Some(task), param) };
        }

        fn queue_inside(queue: *mut c_void) -> bool {
            // SAFETY: a live queue: its destroy has not returned.
            unsafe { os_task_queue_inside(queue.cast()) }
        }
    }

    /// `audio_monitor_create()`.
    ///
    /// # Safety
    ///
    /// `source` is an `obs_source_t *` that outlives the monitor.
    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn audio_monitor_create(source: *mut c_void) -> *mut c_void {
        // SAFETY: the caller's contract.
        unsafe { super::create::<Live>(source) }
    }

    /// `audio_monitor_reset()`.
    ///
    /// # Safety
    ///
    /// `monitor` came from [`audio_monitor_create`] and is not destroyed; the
    /// caller holds `monitoring_mutex`.
    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn audio_monitor_reset(monitor: *mut c_void) {
        // SAFETY: the caller's contract.
        unsafe { super::reset::<Live>(monitor) };
    }

    /// `audio_monitor_reset_finish()`.
    ///
    /// # Safety
    ///
    /// The core is live; the caller does not hold `monitoring_mutex`.
    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn audio_monitor_reset_finish() {
        // SAFETY: the caller's contract.
        unsafe { super::reset_finish::<Live>() };
    }

    /// `audio_monitor_destroy()`.
    ///
    /// # Safety
    ///
    /// `monitor` is NULL, or came from [`audio_monitor_create`] and is not
    /// used again.
    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn audio_monitor_destroy(monitor: *mut c_void) {
        // SAFETY: the caller's contract.
        unsafe { super::destroy::<Live>(monitor) };
    }
}
