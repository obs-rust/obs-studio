//! C ABI for `libobs/audio-monitoring/pulse/pulseaudio-output-adapter.c.h`
//! (#7072).
//!
//! `audio_monitor_create()`, `audio_monitor_reset()` and
//! `audio_monitor_destroy()` are the C names `obs-internal.h` and
//! `pulseaudio-output.h` already declare without `EXPORT`; the existing
//! hidden-symbol list (`obs-audio-monitoring-wasapi_monitor.txt`) covers all
//! three, so this module adds no export fragment. Every other name here is an
//! adapter step declared by `pulseaudio-output-adapter.h` and compiled only
//! on Linux and FreeBSD with `ENABLE_PULSEAUDIO`.
//!
//! The opaque handles are Copy newtypes around the C pointers: the safe core
//! never sees a pointer, and the adapter remains the only side that
//! dereferences one.

#![cfg(all(
    feature = "pulseaudio",
    any(target_os = "linux", target_os = "freebsd")
))]

use std::ffi::{CStr, CString, c_char, c_int, c_long, c_void};
use std::ptr;

use crate::pulse_format::DropSplit;
use crate::pulse_monitor::SinkResult;
use crate::pulse_output::{self as core, Audio, Host, Timing};

/// `struct audio_monitor *`.
#[derive(Clone, Copy)]
pub struct Monitor(*mut c_void);
/// `obs_source_t *`.
#[derive(Clone, Copy)]
pub struct Source(*mut c_void);
/// `obs_data_t *`.
#[derive(Clone, Copy)]
pub struct Settings(*mut c_void);
/// `struct pulse_out_playback *`.
#[derive(Clone, Copy)]
pub struct Playback(*mut c_void);
/// `struct pulse_out_write *`.
#[derive(Clone, Copy)]
pub struct Write(*mut c_void);
/// `struct sink_event *`.
#[derive(Clone, Copy)]
pub struct Event(*mut c_void);
/// `os_task_queue_t *`.
#[derive(Clone, Copy)]
pub struct Queue(*mut c_void);
/// `const pa_server_info *` or `const pa_sink_info *`.
#[derive(Clone, Copy)]
pub struct Info(*const c_void);

/// `struct pulse_out_timing`.
#[repr(C)]
#[derive(Default, Clone, Copy)]
struct PulseOutTiming {
    valid: bool,
    write_index_corrupt: bool,
    read_index_corrupt: bool,
    write_index: i64,
    read_index: i64,
    playing: bool,
    age_usec: u64,
    has_attr: bool,
    attr_tlength: u32,
}

/// `struct pulseaudio_monitor_drop`.
#[repr(C)]
#[derive(Default, Clone, Copy)]
struct DropSplitC {
    unwritten: usize,
    rewind: usize,
}

/// `struct audio_data` of `media-io/audio-io.h`.
#[repr(C)]
struct AudioDataC {
    data: [*mut u8; core::MAX_AV_PLANES],
    frames: u32,
    timestamp: u64,
}

type FailedCb = unsafe extern "C" fn();
type SinkEventCb = unsafe extern "C" fn(*mut c_void, u32, u32, *mut c_void);
type ServerInfoCb = unsafe extern "C" fn(*mut c_void, *const c_void, *mut c_void);
type SinkInfoCb = unsafe extern "C" fn(*mut c_void, *const c_void, c_int, *mut c_void);
type CaptureCb = unsafe extern "C" fn(*mut c_void, *mut c_void, *const c_void, bool);
type TaskCb = unsafe extern "C" fn(*mut c_void);

unsafe extern "C" {
    fn pulse_out_zero_monitor() -> *mut c_void;
    fn pulse_out_duplicate_monitor(monitor: *const c_void) -> *mut c_void;
    fn pulse_out_install_monitor(monitor: *mut c_void, new_monitor: *const c_void);
    fn pulse_out_free_monitor(monitor: *mut c_void);
    fn pulse_out_mark_ignored(monitor: *mut c_void, source: *mut c_void);

    fn pulse_out_source(monitor: *const c_void) -> *mut c_void;
    fn pulse_out_set_source(monitor: *mut c_void, source: *mut c_void);
    fn pulse_out_stream(monitor: *const c_void) -> *mut c_void;
    fn pulse_out_set_stream(monitor: *mut c_void, stream: *mut c_void);
    fn pulse_out_device(monitor: *const c_void) -> *const c_char;
    fn pulse_out_set_device(monitor: *mut c_void, device: *mut c_char);
    fn pulse_out_free_device(monitor: *mut c_void);
    fn pulse_out_set_default_device(monitor: *mut c_void);
    fn pulse_out_attr_tlength(monitor: *const c_void) -> u32;
    fn pulse_out_resampler(monitor: *const c_void) -> *mut c_void;
    fn pulse_out_bytes_per_frame(monitor: *const c_void) -> u64;
    fn pulse_out_samples_per_sec(monitor: *const c_void) -> u64;
    fn pulse_out_format(monitor: *const c_void) -> i32;
    fn pulse_out_set_format(monitor: *mut c_void, format: i32);
    fn pulse_out_set_sink_fields(monitor: *mut c_void, sink_idx: u32, rate: u32, channels: u8);
    fn pulse_out_set_speakers(monitor: *mut c_void);
    fn pulse_out_set_frame_size(monitor: *mut c_void);
    fn pulse_out_packets(monitor: *const c_void) -> u64;
    fn pulse_out_frames(monitor: *const c_void) -> u64;
    fn pulse_out_count_packet(monitor: *mut c_void, frames: u32);
    fn pulse_out_clear_counts(monitor: *mut c_void);
    fn pulse_out_queued_size(monitor: *const c_void) -> usize;
    fn pulse_out_add_rewind(monitor: *mut c_void, rewind: usize);
    fn pulse_out_sink_idx(monitor: *const c_void) -> u32;
    fn pulse_out_ignore(monitor: *const c_void) -> bool;
    fn pulse_out_set_ignore(monitor: *mut c_void, ignore: bool);
    fn pulse_out_fallback(monitor: *const c_void) -> bool;
    fn pulse_out_set_fallback(monitor: *mut c_void, fallback: bool);

    fn pulse_out_grow(queued: usize, tlength: u32) -> bool;
    fn pulse_out_uncork(queued: usize, tlength: u32) -> bool;
    fn pulse_out_write_more(queued: usize) -> bool;
    fn pulse_out_write_short(asked: usize, queued: usize) -> bool;
    fn pulse_out_playback_idle(activate_refs: c_long) -> bool;
    fn pulse_out_playback_bytes(bytes_per_frame: u64, frames: u32) -> usize;
    fn pulse_out_needs_volume(volume: f32) -> bool;
    fn pulse_out_sink_result(eol: c_int) -> i32;
    fn pulse_out_has_device(id: *const c_char) -> bool;
    fn pulse_out_self_monitor_check(output_flags: u32) -> bool;
    fn pulse_out_is_default(id: *const c_char) -> bool;
    fn pulse_out_fallback_sink(format: i32, id: *const c_char) -> bool;
    fn pulse_out_sink_named(device: *const c_char) -> bool;
    fn pulse_out_format_invalid(format: i32) -> bool;
    fn pulse_out_event_queued(event: u32) -> bool;
    fn pulse_out_context_state_good(state: u32) -> bool;
    fn pulse_out_last_monitor(count: usize) -> bool;
    fn pulse_out_reset_on_sink_event(
        event: u32,
        event_idx: u32,
        sink_idx: u32,
        fallback: bool,
    ) -> bool;
    fn pulse_out_queued_bytes(
        write_index: i64,
        read_index: i64,
        played_usec: u64,
        bytes_per_sec: u64,
        unwritten: usize,
    ) -> u64;
    fn pulse_out_drop_split(
        excess_usec: u64,
        bytes_per_sec: u64,
        bytes_per_frame: u64,
        unwritten: usize,
    ) -> DropSplitC;
    fn pulse_out_sink_format(format: i32) -> i32;
    fn pulse_out_sink_channels(channels: u8) -> u8;

    fn pulse_out_playback_create(monitor: *mut c_void) -> *mut c_void;
    fn pulse_out_playback_destroy(playback: *mut c_void);
    fn pulse_out_playback_lock(monitor: *mut c_void);
    fn pulse_out_playback_try_lock(monitor: *mut c_void) -> bool;
    fn pulse_out_playback_unlock(monitor: *mut c_void);
    fn pulse_out_activate_refs(source: *mut c_void) -> c_long;
    fn pulse_out_user_volume(source: *const c_void) -> f32;
    fn pulse_out_resample(playback: *mut c_void, audio_data: *const AudioDataC) -> bool;
    fn pulse_out_playback_frames(playback: *const c_void) -> u32;
    fn pulse_out_playback_volume(playback: *mut c_void, volume: f32);
    fn pulse_out_playback_push(playback: *mut c_void, bytes: usize);

    fn pulse_out_grow_buffer_attr(monitor: *mut c_void);
    fn pulse_out_get_timing(monitor: *mut c_void, timing: *mut PulseOutTiming) -> bool;
    fn pulse_out_set_buffer_attr(monitor: *mut c_void);
    fn pulse_out_stream_is_corked(monitor: *mut c_void) -> i32;
    fn pulse_out_stream_failed(monitor: *mut c_void) -> bool;
    fn pulse_out_stream_cork(monitor: *mut c_void, cork: c_int);
    fn pulse_out_begin_write(monitor: *mut c_void, queued: usize) -> *mut c_void;
    fn pulse_out_write_bytes(write: *const c_void) -> usize;
    fn pulse_out_cancel_write(write: *mut c_void);
    fn pulse_out_write_data(write: *mut c_void, bytes: usize);
    fn pulse_out_free_write(write: *mut c_void);
    fn pulse_out_deque_pop(monitor: *mut c_void, data: *mut c_void, bytes: usize);
    fn pulse_out_deque_free(monitor: *mut c_void);
    fn pulse_out_now_ns() -> u64;
    fn pulse_out_mul_div(num: u64, mul: u64, div: u64) -> u64;
    fn pulse_out_backlog_excess(
        monitor: *mut c_void,
        now_ns: u64,
        queued_usec: u64,
        target_usec: u64,
    ) -> u64;

    fn pulse_out_get_server_info(monitor: *mut c_void, cb: ServerInfoCb) -> i32;
    fn pulse_out_get_sink_info(monitor: *mut c_void, device: *const c_char, cb: SinkInfoCb) -> i32;
    fn pulse_out_server_name(info: *const c_void) -> *const c_char;
    fn pulse_out_server_version(info: *const c_void) -> *const c_char;
    fn pulse_out_sink_info_format(info: *const c_void) -> i32;
    fn pulse_out_sink_info_rate(info: *const c_void) -> u32;
    fn pulse_out_sink_info_channels(info: *const c_void) -> u8;
    fn pulse_out_sink_info_index(info: *const c_void) -> u32;
    fn pulse_out_sample_format_name(format: i32) -> *const c_char;

    fn pulse_out_init_mutex(monitor: *mut c_void);
    fn pulse_out_monitoring_device_id() -> *const c_char;
    fn pulse_out_source_output_flags(source: *const c_void) -> u32;
    fn pulse_out_source_settings(source: *mut c_void) -> *mut c_void;
    fn pulse_out_settings_device_id(settings: *mut c_void) -> *const c_char;
    fn pulse_out_release_settings(settings: *mut c_void);
    fn pulse_out_devices_match(id1: *const c_char, id2: *const c_char) -> bool;
    fn pulse_out_init_context();
    fn pulse_out_strdup(str: *const c_char) -> *mut c_char;
    fn pulse_out_sample_spec_valid(monitor: *const c_void) -> bool;
    fn pulse_out_create_resampler(monitor: *mut c_void) -> bool;
    fn pulse_out_resampler_destroy(resampler: *mut c_void);
    fn pulse_out_create_stream(monitor: *mut c_void) -> bool;
    fn pulse_out_prepare_attr(monitor: *mut c_void);
    fn pulse_out_unref_context();
    fn pulse_out_context_lock();
    fn pulse_out_context_unlock();
    fn pulse_out_context_signal();
    fn pulse_out_context_good() -> bool;
    fn pulse_out_set_failed_callback(cb: FailedCb);
    fn pulse_out_subscribe_sinks(cb: SinkEventCb);
    fn pulse_out_stream_disconnect(monitor: *mut c_void) -> bool;
    fn pulse_out_stream_disconnect_when_ready(monitor: *mut c_void);
    fn pulse_out_stream_clear_write_callback(monitor: *mut c_void);
    fn pulse_out_stream_unref(monitor: *mut c_void);
    fn pulse_out_stream_context_state(monitor: *const c_void, state: *mut u32) -> bool;
    fn pulse_out_connect_playback(
        monitor: *mut c_void,
        device: *const c_char,
        fallback: bool,
        id: *const c_char,
    ) -> i32;

    fn pulse_out_sink_lock();
    fn pulse_out_sink_unlock();
    fn pulse_out_has_queue() -> bool;
    fn pulse_out_create_queue();
    fn pulse_out_take_queue() -> *mut c_void;
    fn pulse_out_destroy_queue(queue: *mut c_void);
    fn pulse_out_event_new(event: u32, idx: u32) -> *mut c_void;
    fn pulse_out_event_type(event: *const c_void) -> u32;
    fn pulse_out_event_index(event: *const c_void) -> u32;
    fn pulse_out_free_event(event: *mut c_void);
    fn pulse_out_queue_task(kind: c_int, event: *mut c_void, cb: TaskCb);
    fn pulse_out_server_lost_queued() -> bool;
    fn pulse_out_set_server_lost_queued(queued: bool);
    fn pulse_out_server_lost_delay() -> u32;
    fn pulse_out_set_server_lost_delay(delay_ms: u32);
    fn pulse_out_stream_lost_retry() -> u64;
    fn pulse_out_set_stream_lost_retry(retry_ns: u64);
    fn pulse_out_sleep_ms(ms: u32);
    fn pulse_out_reset_audio_monitoring();
    fn pulse_out_monitors_lock();
    fn pulse_out_monitors_unlock();
    fn pulse_out_monitor_count() -> usize;
    fn pulse_out_monitor_at(index: usize) -> *mut c_void;
    fn pulse_out_register_monitor(monitor: *mut c_void);
    fn pulse_out_unregister_monitor(monitor: *mut c_void);
    fn pulse_out_add_capture_callback(monitor: *mut c_void, cb: CaptureCb);
    fn pulse_out_remove_capture_callback(monitor: *mut c_void, cb: CaptureCb);

    fn pulse_out_log_server(name: *const c_char, version: *const c_char);
    fn pulse_out_log_sink_format(format: *const c_char, rate: u32, channels: u8);
    fn pulse_out_log_format_unsupported(from: *const c_char, to: *const c_char);
    fn pulse_out_log_channels_unsupported(from: u8, to: u8);
    fn pulse_out_log_dropped(device: *const c_char, behind_ms: u64, dropped_ms: u64);
    fn pulse_out_log_stopped(device: *const c_char);
    fn pulse_out_log_counts(packets: u64, frames: u64);
    fn pulse_out_log_feedback(device_id: *const c_char);
    fn pulse_out_log_no_server_info();
    fn pulse_out_log_no_sink_info();
    fn pulse_out_log_fallback(device: *const c_char);
    fn pulse_out_log_invalid_source_info();
    fn pulse_out_log_invalid_spec();
    fn pulse_out_log_resampler_failed(func: *const c_char);
    fn pulse_out_log_no_stream();
    fn pulse_out_log_no_connect();
    fn pulse_out_log_started(device: *const c_char, fallback: bool);
    fn pulse_out_log_server_lost();
    fn pulse_out_log_stream_lost(device: *const c_char);
}

fn owned(ptr: *const c_char) -> Option<Vec<u8>> {
    if ptr.is_null() {
        return None;
    }
    // SAFETY: the adapter returns a live NUL-terminated string for this call.
    Some(unsafe { CStr::from_ptr(ptr) }.to_bytes().to_vec())
}

fn c_string(bytes: &[u8]) -> Option<CString> {
    CString::new(bytes).ok()
}

fn c_ptr(string: &Option<CString>) -> *const c_char {
    string.as_ref().map_or(ptr::null(), |s| s.as_ptr())
}

fn c_opt(bytes: Option<&[u8]>) -> Option<CString> {
    bytes.and_then(c_string)
}

fn log_two(name: Option<&[u8]>, version: Option<&[u8]>) {
    let name = c_opt(name);
    let version = c_opt(version);
    // SAFETY: both pointers are live CString data or null for this call.
    unsafe { pulse_out_log_server(c_ptr(&name), c_ptr(&version)) };
}

/// The stateless adapter host. All state lives in the C translation unit.
#[derive(Clone, Copy)]
pub struct Adapter;

impl Host for Adapter {
    type Monitor = Monitor;
    type Source = Source;
    type Settings = Settings;
    type Playback = Playback;
    type Write = Write;
    type Event = Event;
    type Queue = Queue;
    type Info = Info;

    fn new_monitor(&mut self) -> Monitor {
        // SAFETY: adapter allocation.
        Monitor(unsafe { pulse_out_zero_monitor() })
    }

    fn duplicate_monitor(&mut self, monitor: Monitor) -> Monitor {
        // SAFETY: monitor is a live handle.
        Monitor(unsafe { pulse_out_duplicate_monitor(monitor.0) })
    }

    fn install_monitor(&mut self, monitor: Monitor, new_monitor: Monitor) {
        // SAFETY: both are live handles.
        unsafe { pulse_out_install_monitor(monitor.0, new_monitor.0) };
    }

    fn release_monitor(&mut self, monitor: Monitor) {
        // SAFETY: monitor is a live handle.
        unsafe { pulse_out_free_monitor(monitor.0) };
    }

    fn mark_ignored(&mut self, monitor: Monitor, source: Option<Source>) {
        // SAFETY: monitor is live; a null source is the C's null.
        unsafe { pulse_out_mark_ignored(monitor.0, source.map_or(ptr::null_mut(), |s| s.0)) };
    }

    fn source(&mut self, monitor: Monitor) -> Option<Source> {
        // SAFETY: monitor is live.
        let source = unsafe { pulse_out_source(monitor.0) };
        if source.is_null() {
            None
        } else {
            Some(Source(source))
        }
    }

    fn set_source(&mut self, monitor: Monitor, source: Source) {
        // SAFETY: live handles.
        unsafe { pulse_out_set_source(monitor.0, source.0) };
    }

    fn has_stream(&mut self, monitor: Monitor) -> bool {
        // SAFETY: monitor is live.
        !unsafe { pulse_out_stream(monitor.0) }.is_null()
    }

    fn set_stream_none(&mut self, monitor: Monitor) {
        // SAFETY: live handle.
        unsafe { pulse_out_set_stream(monitor.0, ptr::null_mut()) };
    }

    fn device(&mut self, monitor: Monitor) -> Option<Vec<u8>> {
        // SAFETY: monitor is live.
        owned(unsafe { pulse_out_device(monitor.0) })
    }

    fn set_device(&mut self, monitor: Monitor, id: &[u8]) {
        let Some(id) = c_string(id) else {
            return;
        };
        // SAFETY: the adapter copies the string into its own allocation.
        let device = unsafe { pulse_out_strdup(id.as_ptr()) };
        // SAFETY: live handle and adapter allocation.
        unsafe { pulse_out_set_device(monitor.0, device) };
    }

    fn free_device(&mut self, monitor: Monitor) {
        // SAFETY: live handle.
        unsafe { pulse_out_free_device(monitor.0) };
    }

    fn set_default_device(&mut self, monitor: Monitor) {
        // SAFETY: live handle.
        unsafe { pulse_out_set_default_device(monitor.0) };
    }

    fn attr_tlength(&mut self, monitor: Monitor) -> u32 {
        // SAFETY: live handle.
        unsafe { pulse_out_attr_tlength(monitor.0) }
    }

    fn grow_buffer_attr(&mut self, monitor: Monitor) {
        // SAFETY: live handle.
        unsafe { pulse_out_grow_buffer_attr(monitor.0) };
    }

    fn set_buffer_attr(&mut self, monitor: Monitor) {
        // SAFETY: live handle.
        unsafe { pulse_out_set_buffer_attr(monitor.0) };
    }

    fn bytes_per_frame(&mut self, monitor: Monitor) -> u64 {
        // SAFETY: live handle.
        unsafe { pulse_out_bytes_per_frame(monitor.0) }
    }

    fn samples_per_sec(&mut self, monitor: Monitor) -> u64 {
        // SAFETY: live handle.
        unsafe { pulse_out_samples_per_sec(monitor.0) }
    }

    fn format(&mut self, monitor: Monitor) -> i32 {
        // SAFETY: live handle.
        unsafe { pulse_out_format(monitor.0) }
    }

    fn set_format(&mut self, monitor: Monitor, format: i32) {
        // SAFETY: live handle.
        unsafe { pulse_out_set_format(monitor.0, format) };
    }

    fn set_sink_fields(&mut self, monitor: Monitor, sink_idx: u32, rate: u32, channels: u8) {
        // SAFETY: live handle.
        unsafe { pulse_out_set_sink_fields(monitor.0, sink_idx, rate, channels) };
    }

    fn set_speakers(&mut self, monitor: Monitor) {
        // SAFETY: live handle.
        unsafe { pulse_out_set_speakers(monitor.0) };
    }

    fn set_frame_size(&mut self, monitor: Monitor) {
        // SAFETY: live handle.
        unsafe { pulse_out_set_frame_size(monitor.0) };
    }

    fn packets(&mut self, monitor: Monitor) -> u64 {
        // SAFETY: live handle.
        unsafe { pulse_out_packets(monitor.0) }
    }

    fn frames(&mut self, monitor: Monitor) -> u64 {
        // SAFETY: live handle.
        unsafe { pulse_out_frames(monitor.0) }
    }

    fn count_packet(&mut self, monitor: Monitor, frames: u32) {
        // SAFETY: live handle.
        unsafe { pulse_out_count_packet(monitor.0, frames) };
    }

    fn clear_counts(&mut self, monitor: Monitor) {
        // SAFETY: live handle.
        unsafe { pulse_out_clear_counts(monitor.0) };
    }

    fn queued_size(&mut self, monitor: Monitor) -> usize {
        // SAFETY: live handle.
        unsafe { pulse_out_queued_size(monitor.0) }
    }

    fn add_rewind(&mut self, monitor: Monitor, rewind: usize) {
        // SAFETY: live handle.
        unsafe { pulse_out_add_rewind(monitor.0, rewind) };
    }

    fn sink_idx(&mut self, monitor: Monitor) -> u32 {
        // SAFETY: live handle.
        unsafe { pulse_out_sink_idx(monitor.0) }
    }

    fn ignore(&mut self, monitor: Monitor) -> bool {
        // SAFETY: live handle.
        unsafe { pulse_out_ignore(monitor.0) }
    }

    fn set_ignore(&mut self, monitor: Monitor, ignore: bool) {
        // SAFETY: live handle.
        unsafe { pulse_out_set_ignore(monitor.0, ignore) };
    }

    fn fallback(&mut self, monitor: Monitor) -> bool {
        // SAFETY: live handle.
        unsafe { pulse_out_fallback(monitor.0) }
    }

    fn set_fallback(&mut self, monitor: Monitor, fallback: bool) {
        // SAFETY: live handle.
        unsafe { pulse_out_set_fallback(monitor.0, fallback) };
    }

    fn timing(&mut self, monitor: Monitor) -> Option<Timing> {
        let mut timing = PulseOutTiming::default();
        // SAFETY: live handle and local output.
        if !unsafe { pulse_out_get_timing(monitor.0, &mut timing) } {
            return None;
        }
        Some(Timing {
            valid: timing.valid,
            write_index_corrupt: timing.write_index_corrupt,
            read_index_corrupt: timing.read_index_corrupt,
            write_index: timing.write_index,
            read_index: timing.read_index,
            playing: timing.playing,
            age_usec: timing.age_usec,
            has_attr: timing.has_attr,
            attr_tlength: timing.attr_tlength,
        })
    }

    fn queued_bytes(
        &mut self,
        write_index: i64,
        read_index: i64,
        played_usec: u64,
        bytes_per_sec: u64,
        unwritten: usize,
    ) -> u64 {
        // SAFETY: pure adapter call.
        unsafe {
            pulse_out_queued_bytes(
                write_index,
                read_index,
                played_usec,
                bytes_per_sec,
                unwritten,
            )
        }
    }

    fn drop_split(
        &mut self,
        excess_usec: u64,
        bytes_per_sec: u64,
        bytes_per_frame: u64,
        unwritten: usize,
    ) -> DropSplit {
        // SAFETY: pure adapter call.
        let drop =
            unsafe { pulse_out_drop_split(excess_usec, bytes_per_sec, bytes_per_frame, unwritten) };
        DropSplit {
            unwritten: drop.unwritten,
            rewind: drop.rewind,
        }
    }

    fn backlog_excess(
        &mut self,
        monitor: Monitor,
        now_ns: u64,
        queued_usec: u64,
        target_usec: u64,
    ) -> u64 {
        // SAFETY: live handle and pure values.
        unsafe { pulse_out_backlog_excess(monitor.0, now_ns, queued_usec, target_usec) }
    }

    fn now_ns(&mut self) -> u64 {
        // SAFETY: pure adapter call.
        unsafe { pulse_out_now_ns() }
    }

    fn mul_div(&mut self, num: u64, mul: u64, div: u64) -> u64 {
        // SAFETY: pure adapter call.
        unsafe { pulse_out_mul_div(num, mul, div) }
    }

    fn grow(&mut self, queued: usize, tlength: u32) -> bool {
        // SAFETY: pure adapter call.
        unsafe { pulse_out_grow(queued, tlength) }
    }

    fn uncork(&mut self, queued: usize, tlength: u32) -> bool {
        // SAFETY: pure adapter call.
        unsafe { pulse_out_uncork(queued, tlength) }
    }

    fn write_more(&mut self, queued: usize) -> bool {
        // SAFETY: pure adapter call.
        unsafe { pulse_out_write_more(queued) }
    }

    fn write_short(&mut self, asked: usize, queued: usize) -> bool {
        // SAFETY: pure adapter call.
        unsafe { pulse_out_write_short(asked, queued) }
    }

    fn playback_idle(&mut self, activate_refs: i64) -> bool {
        // SAFETY: pure adapter call; the C `long` is the same width as i64 on
        // the hosts this module compiles for.
        unsafe { pulse_out_playback_idle(activate_refs as c_long) }
    }

    fn playback_bytes(&mut self, bytes_per_frame: u64, frames: u32) -> usize {
        // SAFETY: pure adapter call.
        unsafe { pulse_out_playback_bytes(bytes_per_frame, frames) }
    }

    fn needs_volume(&mut self, volume: f32) -> bool {
        // SAFETY: pure adapter call.
        unsafe { pulse_out_needs_volume(volume) }
    }

    fn sink_result(&mut self, eol: i32) -> SinkResult {
        // SAFETY: pure adapter call.
        match unsafe { pulse_out_sink_result(eol) } {
            0 => SinkResult::Info,
            1 => SinkResult::End,
            _ => SinkResult::Error,
        }
    }

    fn has_device(&mut self, id: Option<&[u8]>) -> bool {
        let id = c_opt(id);
        // SAFETY: pointer is live or null for this call.
        unsafe { pulse_out_has_device(c_ptr(&id)) }
    }

    fn self_monitor_check(&mut self, output_flags: u32) -> bool {
        // SAFETY: pure adapter call.
        unsafe { pulse_out_self_monitor_check(output_flags) }
    }

    fn is_default(&mut self, id: Option<&[u8]>) -> bool {
        let id = c_opt(id);
        // SAFETY: pointer is live or null for this call.
        unsafe { pulse_out_is_default(c_ptr(&id)) }
    }

    fn fallback_sink(&mut self, format: i32, id: Option<&[u8]>) -> bool {
        let id = c_opt(id);
        // SAFETY: pointer is live or null for this call.
        unsafe { pulse_out_fallback_sink(format, c_ptr(&id)) }
    }

    fn sink_named(&mut self, device: Option<&[u8]>) -> bool {
        let device = c_opt(device);
        // SAFETY: pointer is live or null for this call.
        unsafe { pulse_out_sink_named(c_ptr(&device)) }
    }

    fn format_invalid(&mut self, format: i32) -> bool {
        // SAFETY: pure adapter call.
        unsafe { pulse_out_format_invalid(format) }
    }

    fn event_queued(&mut self, event: u32) -> bool {
        // SAFETY: pure adapter call.
        unsafe { pulse_out_event_queued(event) }
    }

    fn context_state_good(&mut self, state: u32) -> bool {
        // SAFETY: pure adapter call.
        unsafe { pulse_out_context_state_good(state) }
    }

    fn last_monitor(&mut self, count: usize) -> bool {
        // SAFETY: pure adapter call.
        unsafe { pulse_out_last_monitor(count) }
    }

    fn reset_on_sink_event(
        &mut self,
        event: u32,
        event_idx: u32,
        sink_idx: u32,
        fallback: bool,
    ) -> bool {
        // SAFETY: pure adapter call.
        unsafe { pulse_out_reset_on_sink_event(event, event_idx, sink_idx, fallback) }
    }

    fn sink_format(&mut self, format: i32) -> i32 {
        // SAFETY: pure adapter call.
        unsafe { pulse_out_sink_format(format) }
    }

    fn sink_channels(&mut self, channels: u8) -> u8 {
        // SAFETY: pure adapter call.
        unsafe { pulse_out_sink_channels(channels) }
    }

    fn stream_is_corked(&mut self, monitor: Monitor) -> i32 {
        // SAFETY: live handle.
        unsafe { pulse_out_stream_is_corked(monitor.0) }
    }

    fn stream_failed(&mut self, monitor: Monitor) -> bool {
        // SAFETY: live handle.
        unsafe { pulse_out_stream_failed(monitor.0) }
    }

    fn stream_cork(&mut self, monitor: Monitor, cork: bool) {
        // SAFETY: live handle.
        unsafe { pulse_out_stream_cork(monitor.0, if cork { 1 } else { 0 }) };
    }

    fn begin_write(&mut self, monitor: Monitor, queued: usize) -> Option<Write> {
        // SAFETY: live handle.
        let write = unsafe { pulse_out_begin_write(monitor.0, queued) };
        if write.is_null() {
            None
        } else {
            Some(Write(write))
        }
    }

    fn write_bytes(&mut self, write: Write) -> usize {
        // SAFETY: live handle.
        unsafe { pulse_out_write_bytes(write.0) }
    }

    fn cancel_write(&mut self, write: Write) {
        // SAFETY: live handle.
        unsafe { pulse_out_cancel_write(write.0) };
    }

    fn write_data(&mut self, write: Write, bytes: usize) {
        // SAFETY: live handle.
        unsafe { pulse_out_write_data(write.0, bytes) };
    }

    fn free_write(&mut self, write: Write) {
        // SAFETY: live handle.
        unsafe { pulse_out_free_write(write.0) };
    }

    fn deque_pop(&mut self, monitor: Monitor, bytes: usize) {
        // SAFETY: live handle; the adapter pops into a scratch allocation.
        unsafe { pulse_out_deque_pop(monitor.0, ptr::null_mut(), bytes) };
    }

    fn deque_free(&mut self, monitor: Monitor) {
        // SAFETY: live handle.
        unsafe { pulse_out_deque_free(monitor.0) };
    }

    fn playback_create(&mut self, monitor: Monitor) -> Playback {
        // SAFETY: live handle.
        Playback(unsafe { pulse_out_playback_create(monitor.0) })
    }

    fn playback_destroy(&mut self, playback: Playback) {
        // SAFETY: live handle.
        unsafe { pulse_out_playback_destroy(playback.0) };
    }

    fn playback_lock(&mut self, monitor: Monitor) {
        // SAFETY: live handle.
        unsafe { pulse_out_playback_lock(monitor.0) };
    }

    fn playback_try_lock(&mut self, monitor: Monitor) -> bool {
        // SAFETY: live handle.
        unsafe { pulse_out_playback_try_lock(monitor.0) }
    }

    fn playback_unlock(&mut self, monitor: Monitor) {
        // SAFETY: live handle.
        unsafe { pulse_out_playback_unlock(monitor.0) };
    }

    fn activate_refs(&mut self, source: Source) -> i64 {
        // SAFETY: live handle.
        unsafe { pulse_out_activate_refs(source.0) as i64 }
    }

    fn user_volume(&mut self, source: Source) -> f32 {
        // SAFETY: live handle.
        unsafe { pulse_out_user_volume(source.0) }
    }

    fn resample(&mut self, playback: Playback, audio: &Audio) -> bool {
        let mut data = [ptr::null_mut(); core::MAX_AV_PLANES];
        for (slot, plane) in data.iter_mut().zip(audio.data.iter()) {
            *slot = if plane.is_empty() {
                ptr::null_mut()
            } else {
                plane.as_ptr().cast_mut()
            };
        }
        let audio = AudioDataC {
            data,
            frames: audio.frames,
            timestamp: 0,
        };
        // SAFETY: live playback and a local audio packet.
        unsafe { pulse_out_resample(playback.0, &audio) }
    }

    fn playback_frames(&mut self, playback: Playback) -> u32 {
        // SAFETY: live handle.
        unsafe { pulse_out_playback_frames(playback.0) }
    }

    fn playback_volume(&mut self, playback: Playback, volume: f32) {
        // SAFETY: live handle.
        unsafe { pulse_out_playback_volume(playback.0, volume) };
    }

    fn playback_push(&mut self, playback: Playback, bytes: usize) {
        // SAFETY: live handle.
        unsafe { pulse_out_playback_push(playback.0, bytes) };
    }

    fn get_server_info(&mut self, monitor: Monitor) -> i32 {
        // SAFETY: live handle and the Rust shim's ABI.
        unsafe { pulse_out_get_server_info(monitor.0, server_info_shim) }
    }

    fn get_sink_info(&mut self, monitor: Monitor, device: Option<&[u8]>) -> i32 {
        let device = c_opt(device);
        // SAFETY: live handle, optional string and the Rust shim's ABI.
        unsafe { pulse_out_get_sink_info(monitor.0, c_ptr(&device), sink_info_shim) }
    }

    fn server_name(&mut self, info: Info) -> Option<Vec<u8>> {
        // SAFETY: info is live for this callback.
        owned(unsafe { pulse_out_server_name(info.0) })
    }

    fn server_version(&mut self, info: Info) -> Option<Vec<u8>> {
        // SAFETY: info is live for this callback.
        owned(unsafe { pulse_out_server_version(info.0) })
    }

    fn sink_info_format(&mut self, info: Info) -> i32 {
        // SAFETY: info is live for this callback.
        unsafe { pulse_out_sink_info_format(info.0) }
    }

    fn sink_info_rate(&mut self, info: Info) -> u32 {
        // SAFETY: info is live for this callback.
        unsafe { pulse_out_sink_info_rate(info.0) }
    }

    fn sink_info_channels(&mut self, info: Info) -> u8 {
        // SAFETY: info is live for this callback.
        unsafe { pulse_out_sink_info_channels(info.0) }
    }

    fn sink_info_index(&mut self, info: Info) -> u32 {
        // SAFETY: info is live for this callback.
        unsafe { pulse_out_sink_info_index(info.0) }
    }

    fn sample_format_name(&mut self, format: i32) -> Option<Vec<u8>> {
        // SAFETY: adapter returns a static or null string.
        owned(unsafe { pulse_out_sample_format_name(format) })
    }

    fn init_mutex(&mut self, monitor: Monitor) {
        // SAFETY: live handle.
        unsafe { pulse_out_init_mutex(monitor.0) };
    }

    fn monitoring_device_id(&mut self) -> Option<Vec<u8>> {
        // SAFETY: adapter returns a live string for this call.
        owned(unsafe { pulse_out_monitoring_device_id() })
    }

    fn source_output_flags(&mut self, source: Source) -> u32 {
        // SAFETY: live handle.
        unsafe { pulse_out_source_output_flags(source.0) }
    }

    fn source_settings(&mut self, source: Source) -> Settings {
        // SAFETY: live handle.
        Settings(unsafe { pulse_out_source_settings(source.0) })
    }

    fn settings_device_id(&mut self, settings: Settings) -> Option<Vec<u8>> {
        // SAFETY: settings is live until release_settings().
        owned(unsafe { pulse_out_settings_device_id(settings.0) })
    }

    fn release_settings(&mut self, settings: Settings) {
        // SAFETY: live handle.
        unsafe { pulse_out_release_settings(settings.0) };
    }

    fn devices_match(&mut self, id1: Option<&[u8]>, id2: Option<&[u8]>) -> bool {
        let id1 = c_opt(id1);
        let id2 = c_opt(id2);
        // SAFETY: pointers are live or null for this call.
        unsafe { pulse_out_devices_match(c_ptr(&id1), c_ptr(&id2)) }
    }

    fn init_context(&mut self) {
        // SAFETY: adapter call.
        unsafe { pulse_out_init_context() };
    }

    fn sample_spec_valid(&mut self, monitor: Monitor) -> bool {
        // SAFETY: live handle.
        unsafe { pulse_out_sample_spec_valid(monitor.0) }
    }

    fn create_resampler(&mut self, monitor: Monitor) -> bool {
        // SAFETY: live handle.
        unsafe { pulse_out_create_resampler(monitor.0) }
    }

    fn destroy_resampler(&mut self, monitor: Monitor) {
        // SAFETY: live handle; the adapter reads the resampler field.
        unsafe { pulse_out_resampler_destroy(pulse_out_resampler(monitor.0)) };
    }

    fn create_stream(&mut self, monitor: Monitor) -> bool {
        // SAFETY: live handle.
        unsafe { pulse_out_create_stream(monitor.0) }
    }

    fn prepare_attr(&mut self, monitor: Monitor) {
        // SAFETY: live handle.
        unsafe { pulse_out_prepare_attr(monitor.0) };
    }

    fn unref_context(&mut self) {
        // SAFETY: adapter call.
        unsafe { pulse_out_unref_context() };
    }

    fn context_lock(&mut self) {
        // SAFETY: adapter call.
        unsafe { pulse_out_context_lock() };
    }

    fn context_unlock(&mut self) {
        // SAFETY: adapter call.
        unsafe { pulse_out_context_unlock() };
    }

    fn context_signal(&mut self) {
        // SAFETY: adapter call.
        unsafe { pulse_out_context_signal() };
    }

    fn context_good(&mut self) -> bool {
        // SAFETY: adapter call.
        unsafe { pulse_out_context_good() }
    }

    fn set_failed_callback(&mut self) {
        // SAFETY: the shim has the adapter's callback ABI.
        unsafe { pulse_out_set_failed_callback(context_failed_shim) };
    }

    fn subscribe_sinks(&mut self) {
        // SAFETY: the shim has the adapter's callback ABI.
        unsafe { pulse_out_subscribe_sinks(sink_event_shim) };
    }

    fn stream_disconnect(&mut self, monitor: Monitor) -> bool {
        // SAFETY: live handle.
        unsafe { pulse_out_stream_disconnect(monitor.0) }
    }

    fn stream_disconnect_when_ready(&mut self, monitor: Monitor) {
        // SAFETY: live handle.
        unsafe { pulse_out_stream_disconnect_when_ready(monitor.0) };
    }

    fn stream_clear_write_callback(&mut self, monitor: Monitor) {
        // SAFETY: live handle.
        unsafe { pulse_out_stream_clear_write_callback(monitor.0) };
    }

    fn stream_unref(&mut self, monitor: Monitor) {
        // SAFETY: live handle.
        unsafe { pulse_out_stream_unref(monitor.0) };
    }

    fn stream_context_state(&mut self, monitor: Monitor) -> Option<u32> {
        let mut state = 0_u32;
        // SAFETY: live handle and local output.
        if unsafe { pulse_out_stream_context_state(monitor.0, &mut state) } {
            Some(state)
        } else {
            None
        }
    }

    fn connect_playback(
        &mut self,
        monitor: Monitor,
        device: Option<&[u8]>,
        fallback: bool,
        id: Option<&[u8]>,
    ) -> i32 {
        let device = c_opt(device);
        let id = c_opt(id);
        // SAFETY: live handle and optional strings.
        unsafe { pulse_out_connect_playback(monitor.0, c_ptr(&device), fallback, c_ptr(&id)) }
    }

    fn sink_lock(&mut self) {
        // SAFETY: adapter call.
        unsafe { pulse_out_sink_lock() };
    }

    fn sink_unlock(&mut self) {
        // SAFETY: adapter call.
        unsafe { pulse_out_sink_unlock() };
    }

    fn has_queue(&mut self) -> bool {
        // SAFETY: adapter call.
        unsafe { pulse_out_has_queue() }
    }

    fn create_queue(&mut self) {
        // SAFETY: adapter call.
        unsafe { pulse_out_create_queue() };
    }

    fn take_queue(&mut self) -> Option<Queue> {
        // SAFETY: adapter call.
        let queue = unsafe { pulse_out_take_queue() };
        if queue.is_null() {
            None
        } else {
            Some(Queue(queue))
        }
    }

    fn destroy_queue(&mut self, queue: Option<Queue>) {
        // SAFETY: optional live handle.
        unsafe { pulse_out_destroy_queue(queue.map_or(ptr::null_mut(), |q| q.0)) };
    }

    fn event_new(&mut self, event: u32, idx: u32) -> Event {
        // SAFETY: adapter allocation.
        Event(unsafe { pulse_out_event_new(event, idx) })
    }

    fn event_type(&mut self, event: Event) -> u32 {
        // SAFETY: live handle.
        unsafe { pulse_out_event_type(event.0) }
    }

    fn event_index(&mut self, event: Event) -> u32 {
        // SAFETY: live handle.
        unsafe { pulse_out_event_index(event.0) }
    }

    fn free_event(&mut self, event: Event) {
        // SAFETY: live handle.
        unsafe { pulse_out_free_event(event.0) };
    }

    fn queue_sink_event(&mut self, event: Event) {
        // SAFETY: the task shim has the adapter's callback ABI.
        unsafe { pulse_out_queue_task(core::TASK_SINK_EVENT, event.0, sink_event_task_shim) };
    }

    fn queue_server_lost(&mut self) {
        // SAFETY: the task shim has the adapter's callback ABI.
        unsafe {
            pulse_out_queue_task(
                core::TASK_SERVER_LOST,
                ptr::null_mut(),
                server_lost_task_shim,
            )
        };
    }

    fn server_lost_queued(&mut self) -> bool {
        // SAFETY: adapter call.
        unsafe { pulse_out_server_lost_queued() }
    }

    fn set_server_lost_queued(&mut self, queued: bool) {
        // SAFETY: adapter call.
        unsafe { pulse_out_set_server_lost_queued(queued) };
    }

    fn server_lost_delay(&mut self) -> u32 {
        // SAFETY: adapter call.
        unsafe { pulse_out_server_lost_delay() }
    }

    fn set_server_lost_delay(&mut self, delay_ms: u32) {
        // SAFETY: adapter call.
        unsafe { pulse_out_set_server_lost_delay(delay_ms) };
    }

    fn queue_stream_lost(&mut self) {
        // SAFETY: the task shim has the adapter's callback ABI.
        unsafe {
            pulse_out_queue_task(
                core::TASK_STREAM_LOST,
                ptr::null_mut(),
                stream_lost_task_shim,
            )
        };
    }

    fn stream_lost_retry(&mut self) -> u64 {
        // SAFETY: adapter call.
        unsafe { pulse_out_stream_lost_retry() }
    }

    fn set_stream_lost_retry(&mut self, retry_ns: u64) {
        // SAFETY: adapter call.
        unsafe { pulse_out_set_stream_lost_retry(retry_ns) };
    }

    fn sleep_ms(&mut self, ms: u32) {
        // SAFETY: adapter call.
        unsafe { pulse_out_sleep_ms(ms) };
    }

    fn reset_audio_monitoring(&mut self) {
        // SAFETY: adapter call.
        unsafe { pulse_out_reset_audio_monitoring() };
    }

    fn monitors_lock(&mut self) {
        // SAFETY: adapter call.
        unsafe { pulse_out_monitors_lock() };
    }

    fn monitors_unlock(&mut self) {
        // SAFETY: adapter call.
        unsafe { pulse_out_monitors_unlock() };
    }

    fn monitor_count(&mut self) -> usize {
        // SAFETY: adapter call.
        unsafe { pulse_out_monitor_count() }
    }

    fn monitor_at(&mut self, index: usize) -> Monitor {
        // SAFETY: adapter returns a registered monitor.
        Monitor(unsafe { pulse_out_monitor_at(index) })
    }

    fn register_monitor(&mut self, monitor: Monitor) {
        // SAFETY: live handle.
        unsafe { pulse_out_register_monitor(monitor.0) };
    }

    fn unregister_monitor(&mut self, monitor: Monitor) {
        // SAFETY: live handle.
        unsafe { pulse_out_unregister_monitor(monitor.0) };
    }

    fn add_capture_callback(&mut self, monitor: Monitor) {
        // SAFETY: the shim has the adapter's callback ABI.
        unsafe { pulse_out_add_capture_callback(monitor.0, audio_playback_shim) };
    }

    fn remove_capture_callback(&mut self, monitor: Monitor) {
        // SAFETY: the shim has the adapter's callback ABI.
        unsafe { pulse_out_remove_capture_callback(monitor.0, audio_playback_shim) };
    }

    fn log_server(&mut self, name: Option<&[u8]>, version: Option<&[u8]>) {
        log_two(name, version);
    }

    fn log_sink_format(&mut self, format: Option<&[u8]>, rate: u32, channels: u8) {
        let format = c_opt(format);
        // SAFETY: pointer is live or null for this call.
        unsafe { pulse_out_log_sink_format(c_ptr(&format), rate, channels) };
    }

    fn log_format_unsupported(&mut self, from: Option<&[u8]>, to: Option<&[u8]>) {
        let from = c_opt(from);
        let to = c_opt(to);
        // SAFETY: pointers are live or null for this call.
        unsafe { pulse_out_log_format_unsupported(c_ptr(&from), c_ptr(&to)) };
    }

    fn log_channels_unsupported(&mut self, from: u8, to: u8) {
        // SAFETY: pure adapter call.
        unsafe { pulse_out_log_channels_unsupported(from, to) };
    }

    fn log_dropped(&mut self, device: Option<&[u8]>, behind_ms: u64, dropped_ms: u64) {
        let device = c_opt(device);
        // SAFETY: pointer is live or null for this call.
        unsafe { pulse_out_log_dropped(c_ptr(&device), behind_ms, dropped_ms) };
    }

    fn log_stopped(&mut self, device: Option<&[u8]>) {
        let device = c_opt(device);
        // SAFETY: pointer is live or null for this call.
        unsafe { pulse_out_log_stopped(c_ptr(&device)) };
    }

    fn log_counts(&mut self, packets: u64, frames: u64) {
        // SAFETY: pure adapter call.
        unsafe { pulse_out_log_counts(packets, frames) };
    }

    fn log_feedback(&mut self, device: Option<&[u8]>) {
        let device = c_opt(device);
        // SAFETY: pointer is live or null for this call.
        unsafe { pulse_out_log_feedback(c_ptr(&device)) };
    }

    fn log_no_server_info(&mut self) {
        // SAFETY: adapter call.
        unsafe { pulse_out_log_no_server_info() };
    }

    fn log_no_sink_info(&mut self) {
        // SAFETY: adapter call.
        unsafe { pulse_out_log_no_sink_info() };
    }

    fn log_fallback(&mut self, device: Option<&[u8]>) {
        let device = c_opt(device);
        // SAFETY: pointer is live or null for this call.
        unsafe { pulse_out_log_fallback(c_ptr(&device)) };
    }

    fn log_invalid_source_info(&mut self) {
        // SAFETY: adapter call.
        unsafe { pulse_out_log_invalid_source_info() };
    }

    fn log_invalid_spec(&mut self) {
        // SAFETY: adapter call.
        unsafe { pulse_out_log_invalid_spec() };
    }

    fn log_resampler_failed(&mut self, func: &[u8]) {
        let func = c_string(func);
        // SAFETY: pointer is live or null for this call.
        unsafe { pulse_out_log_resampler_failed(c_ptr(&func)) };
    }

    fn log_no_stream(&mut self) {
        // SAFETY: adapter call.
        unsafe { pulse_out_log_no_stream() };
    }

    fn log_no_connect(&mut self) {
        // SAFETY: adapter call.
        unsafe { pulse_out_log_no_connect() };
    }

    fn log_started(&mut self, device: Option<&[u8]>, fallback: bool) {
        let device = c_opt(device);
        // SAFETY: pointer is live or null for this call.
        unsafe { pulse_out_log_started(c_ptr(&device), fallback) };
    }

    fn log_server_lost(&mut self) {
        // SAFETY: adapter call.
        unsafe { pulse_out_log_server_lost() };
    }

    fn log_stream_lost(&mut self, device: Option<&[u8]>) {
        let device = c_opt(device);
        // SAFETY: pointer is live or null for this call.
        unsafe { pulse_out_log_stream_lost(c_ptr(&device)) };
    }
}

unsafe extern "C" fn context_failed_shim() {
    let mut host = Adapter;
    core::on_context_failed(&mut host);
}

unsafe extern "C" fn sink_event_shim(
    _context: *mut c_void,
    event: u32,
    index: u32,
    _userdata: *mut c_void,
) {
    let mut host = Adapter;
    core::on_sink_event(&mut host, event, index);
}

unsafe extern "C" fn server_info_shim(
    _context: *mut c_void,
    info: *const c_void,
    _userdata: *mut c_void,
) {
    let mut host = Adapter;
    core::server_info(
        &mut host,
        if info.is_null() {
            None
        } else {
            Some(Info(info))
        },
    );
}

unsafe extern "C" fn sink_info_shim(
    _context: *mut c_void,
    info: *const c_void,
    eol: c_int,
    userdata: *mut c_void,
) {
    let mut host = Adapter;
    core::sink_info(
        &mut host,
        Monitor(userdata),
        if info.is_null() {
            None
        } else {
            Some(Info(info))
        },
        eol,
    );
}

unsafe extern "C" fn audio_playback_shim(
    param: *mut c_void,
    _source: *mut c_void,
    audio_data: *const c_void,
    _muted: bool,
) {
    if param.is_null() || audio_data.is_null() {
        return;
    }

    // SAFETY: the callback's audio_data is live for this call.
    let data = unsafe { &*audio_data.cast::<AudioDataC>() };
    let frames = usize::try_from(data.frames).unwrap_or(0);
    let bytes = frames.saturating_mul(4);
    let mut planes: [&[u8]; core::MAX_AV_PLANES] = [&[][..]; core::MAX_AV_PLANES];
    for (slot, plane) in planes.iter_mut().zip(data.data.iter()) {
        if !plane.is_null() {
            // SAFETY: the C packet promises `frames` floats per plane.
            *slot = unsafe { std::slice::from_raw_parts(*plane, bytes) };
        }
    }

    let audio = Audio {
        data: planes,
        frames: data.frames,
    };
    let mut host = Adapter;
    core::on_audio_playback(&mut host, Monitor(param), Source(_source), &audio);
}

unsafe extern "C" fn sink_event_task_shim(event: *mut c_void) {
    let mut host = Adapter;
    core::handle_sink_event(&mut host, Event(event));
}

unsafe extern "C" fn server_lost_task_shim(_event: *mut c_void) {
    let mut host = Adapter;
    core::handle_server_lost(&mut host);
}

unsafe extern "C" fn stream_lost_task_shim(_event: *mut c_void) {
    let mut host = Adapter;
    core::handle_stream_lost(&mut host);
}

/// `audio_monitor_create()`.
///
/// # Safety
///
/// `source` is an `obs_source_t *` libobs keeps alive for as long as the
/// monitor, as the C requires.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn audio_monitor_create(source: *mut c_void) -> *mut c_void {
    let mut host = Adapter;
    core::create(&mut host, Source(source)).map_or(ptr::null_mut(), |m| m.0)
}

/// `audio_monitor_reset()`.
///
/// # Safety
///
/// `monitor` is a monitor `audio_monitor_create()` returned that the caller
/// still owns; the C dereferences it.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn audio_monitor_reset(monitor: *mut c_void) {
    let mut host = Adapter;
    core::reset(&mut host, Monitor(monitor));
}

/// `audio_monitor_destroy()`.
///
/// # Safety
///
/// `monitor` is a monitor `audio_monitor_create()` returned, released once,
/// or NULL (the C checks it).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn audio_monitor_destroy(monitor: *mut c_void) {
    let mut host = Adapter;
    core::destroy(
        &mut host,
        if monitor.is_null() {
            None
        } else {
            Some(Monitor(monitor))
        },
    );
}

/// The state of the sink-event queue.
#[derive(Default)]
pub struct SinkEvents;

impl SinkEvents {
    pub const fn new() -> Self {
        Self
    }
}

use core::MAX_AV_PLANES;
use obs_media_io::ffi::audio_io::{audio_output_info, resample_info};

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

    /// `blog(level, "%s", message)`.
    fn log(level: c_int, message: &CStr);

    /// `obs->audio.monitoring_device_id`.
    fn monitoring_device_id() -> *const c_char;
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
    /// `da_push_back(obs->audio.monitors, &monitor)`.
    fn register_monitor(monitor: *mut c_void);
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
}

/// `audio_monitor_create()` on libobs `L`; not written yet.
///
/// # Safety
///
/// `source` is an `obs_source_t *` that outlives the monitor.
pub unsafe fn create<L: Libobs>(_source: *mut c_void) -> *mut c_void {
    ptr::null_mut()
}

/// `audio_monitor_reset()` on libobs `L`; not written yet.
///
/// # Safety
///
/// `monitor` came from [`create`] with the same `L`.
pub unsafe fn reset<L: Libobs>(_monitor: *mut c_void) {}

/// `audio_monitor_destroy()` on libobs `L`; not written yet.
///
/// # Safety
///
/// `monitor` came from [`create`] with the same `L` and is not used again.
pub unsafe fn destroy<L: Libobs>(_monitor: *mut c_void) {}
