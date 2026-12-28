//! Safe core of `libobs/audio-monitoring/pulse/pulseaudio-output.c.h` (#7072):
//! the PulseAudio output monitor's lifecycle, capture callback, backlog
//! catch-up and sink-event reconnect.
//!
//! The monitor, its stream, queue and lock and every `pa_*` and libobs call are
//! the host's (`ffi::pulse_output`, as `pulseaudio-output-adapter.c.h` is the
//! C's). [`Host`] asks for each of those steps where the C takes it; this
//! module keeps the decisions and the order.
//!
//! No pointer crosses the boundary: a monitor, source, settings, playback,
//! write, event, queue or info handle is an opaque Copy token of the host.
//! Device ids are copied into owned bytes as soon as they are read, so a
//! released `obs_data_t` cannot leave one dangling.

use crate::pulse_format::{DropSplit, SAMPLE_INVALID};
use crate::pulse_monitor::SinkResult;
use crate::pulse_stream_flags::INVALID_INDEX;

/// `MAX_AV_PLANES` of `media-io/media-io-defs.h`.
pub const MAX_AV_PLANES: usize = 8;

/// `SERVER_LOST_FIRST_DELAY_MS`.
pub const SERVER_LOST_FIRST_DELAY_MS: u32 = 250;
/// `SERVER_LOST_MAX_DELAY_MS`.
pub const SERVER_LOST_MAX_DELAY_MS: u32 = 8000;
/// `SERVER_LOST_SLEEP_MS`.
pub const SERVER_LOST_SLEEP_MS: u32 = 50;
/// `STREAM_LOST_RETRY_NS`: the shortest time between two passes that open
/// failed streams again (#4753).
pub const STREAM_LOST_RETRY_NS: u64 = 1_000_000_000;
/// Attempts allowed when the monitoring device changes while a monitor is
/// being created (#8045).
const MAX_MONITOR_CREATE_ATTEMPTS: usize = 8;

/// `PULSE_OUT_TASK_SINK_EVENT`: the sink-event task's kind.
pub const TASK_SINK_EVENT: i32 = 0;
/// `PULSE_OUT_TASK_SERVER_LOST`: the reconnect task's kind.
pub const TASK_SERVER_LOST: i32 = 1;
/// `PULSE_OUT_TASK_STREAM_LOST`: the failed-stream task's kind.
pub const TASK_STREAM_LOST: i32 = 2;

/// The timing and buffer attributes `drop_backlog()` reads.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Timing {
    /// `struct pulse_out_timing.valid`.
    pub valid: bool,
    /// `struct pulse_out_timing.write_index_corrupt`.
    pub write_index_corrupt: bool,
    /// `struct pulse_out_timing.read_index_corrupt`.
    pub read_index_corrupt: bool,
    /// `struct pulse_out_timing.write_index`.
    pub write_index: i64,
    /// `struct pulse_out_timing.read_index`.
    pub read_index: i64,
    /// `struct pulse_out_timing.playing`.
    pub playing: bool,
    /// `struct pulse_out_timing.age_usec`.
    pub age_usec: u64,
    /// `struct pulse_out_timing.has_attr`.
    pub has_attr: bool,
    /// `struct pulse_out_timing.attr_tlength`.
    pub attr_tlength: u32,
}

/// One `on_audio_playback()` packet: the C's `struct audio_data` as slices.
#[derive(Clone, Copy)]
pub struct Audio<'a> {
    /// `audio_data->data`, one plane per entry.
    pub data: [&'a [u8]; MAX_AV_PLANES],
    /// `audio_data->frames`.
    pub frames: u32,
}

/// The C state the monitor's rules run on. Every method is one statement or
/// one call of `pulseaudio-output.c.h`; the host is the only side that knows
/// what a monitor, a source or an info is.
pub trait Host {
    /// `struct audio_monitor *`.
    type Monitor: Copy + PartialEq;
    /// `obs_source_t *`.
    type Source: Copy;
    /// `obs_data_t *`.
    type Settings: Copy;
    /// `struct pulse_out_playback *`.
    type Playback: Copy;
    /// `struct pulse_out_write *`.
    type Write: Copy;
    /// `struct sink_event *`.
    type Event: Copy;
    /// `os_task_queue_t *`.
    type Queue: Copy;
    /// `const pa_server_info *` or `const pa_sink_info *`.
    type Info: Copy;

    /// `bzalloc(sizeof(struct audio_monitor))`.
    fn new_monitor(&mut self) -> Self::Monitor;
    /// `bmemdup(monitor, sizeof(*monitor))`.
    fn duplicate_monitor(&mut self, monitor: Self::Monitor) -> Self::Monitor;
    /// `*monitor = *new_monitor`.
    fn install_monitor(&mut self, monitor: Self::Monitor, new_monitor: Self::Monitor);
    /// `bfree(monitor)` for the C's stack local or duplicate.
    fn release_monitor(&mut self, monitor: Self::Monitor);
    /// `*monitor = (struct audio_monitor){.source = source, .ignore = true}`.
    fn mark_ignored(&mut self, monitor: Self::Monitor, source: Option<Self::Source>);

    /// `monitor->source`.
    fn source(&mut self, monitor: Self::Monitor) -> Option<Self::Source>;
    /// `monitor->source = source`.
    fn set_source(&mut self, monitor: Self::Monitor, source: Self::Source);
    /// `monitor->stream != NULL`.
    fn has_stream(&mut self, monitor: Self::Monitor) -> bool;
    /// `monitor->stream = NULL`.
    fn set_stream_none(&mut self, monitor: Self::Monitor);
    /// `monitor->device`, copied up to its NUL.
    fn device(&mut self, monitor: Self::Monitor) -> Option<Vec<u8>>;
    /// `monitor->device = pulse_out_strdup(id)`.
    fn set_device(&mut self, monitor: Self::Monitor, id: &[u8]);
    /// `bfree(monitor->device); monitor->device = NULL`.
    fn free_device(&mut self, monitor: Self::Monitor);
    /// `get_default_id(&monitor->device)`.
    fn set_default_device(&mut self, monitor: Self::Monitor);
    /// `monitor->attr.tlength`.
    fn attr_tlength(&mut self, monitor: Self::Monitor) -> u32;
    /// `monitor->attr` grows to the queued size and is set on the stream.
    fn grow_buffer_attr(&mut self, monitor: Self::Monitor);
    /// `pa_stream_set_buffer_attr(monitor->stream, &monitor->attr, NULL, NULL)`,
    /// releasing the operation it returns (#7888).
    fn set_buffer_attr(&mut self, monitor: Self::Monitor);
    /// `monitor->bytes_per_frame`.
    fn bytes_per_frame(&mut self, monitor: Self::Monitor) -> u64;
    /// `monitor->samples_per_sec`.
    fn samples_per_sec(&mut self, monitor: Self::Monitor) -> u64;
    /// `monitor->format`.
    fn format(&mut self, monitor: Self::Monitor) -> i32;
    /// `monitor->format = format`.
    fn set_format(&mut self, monitor: Self::Monitor, format: i32);
    /// `monitor->sink_idx`, `samples_per_sec` and `channels`.
    fn set_sink_fields(&mut self, monitor: Self::Monitor, sink_idx: u32, rate: u32, channels: u8);
    /// `monitor->speakers = pulseaudio_channels_to_obs_speakers(...)`.
    fn set_speakers(&mut self, monitor: Self::Monitor);
    /// `monitor->bytes_per_frame = pa_frame_size(...)`.
    fn set_frame_size(&mut self, monitor: Self::Monitor);
    /// `monitor->packets`.
    fn packets(&mut self, monitor: Self::Monitor) -> u64;
    /// `monitor->frames`.
    fn frames(&mut self, monitor: Self::Monitor) -> u64;
    /// `monitor->packets++; monitor->frames += frames`.
    fn count_packet(&mut self, monitor: Self::Monitor, frames: u32);
    /// `monitor->packets = monitor->frames = 0`.
    fn clear_counts(&mut self, monitor: Self::Monitor);
    /// `monitor->new_data.size`.
    fn queued_size(&mut self, monitor: Self::Monitor) -> usize;
    /// `monitor->rewind += rewind`.
    fn add_rewind(&mut self, monitor: Self::Monitor, rewind: usize);
    /// `monitor->sink_idx`.
    fn sink_idx(&mut self, monitor: Self::Monitor) -> u32;
    /// `monitor->ignore`.
    fn ignore(&mut self, monitor: Self::Monitor) -> bool;
    /// `monitor->ignore = ignore`.
    fn set_ignore(&mut self, monitor: Self::Monitor, ignore: bool);
    /// `monitor->opening`: a number no other opening has. A reset, and a new
    /// monitor at the same address, get another one.
    fn opening(&mut self, monitor: Self::Monitor) -> u64;
    /// `pulse_out_renumber()`: gives the monitor an opening no other has,
    /// so a reopen noted with the old one no longer finds it listed.
    fn renumber(&mut self, monitor: Self::Monitor);
    /// `monitor->fallback`.
    fn fallback(&mut self, monitor: Self::Monitor) -> bool;
    /// `monitor->fallback = fallback`.
    fn set_fallback(&mut self, monitor: Self::Monitor, fallback: bool);

    /// `pulse_out_get_timing()`: `None` when the stream has no timing info.
    fn timing(&mut self, monitor: Self::Monitor) -> Option<Timing>;
    /// `pulse_out_queued_bytes()`.
    fn queued_bytes(
        &mut self,
        write_index: i64,
        read_index: i64,
        played_usec: u64,
        bytes_per_sec: u64,
        unwritten: usize,
    ) -> u64;
    /// `pulse_out_drop_split()`.
    fn drop_split(
        &mut self,
        excess_usec: u64,
        bytes_per_sec: u64,
        bytes_per_frame: u64,
        unwritten: usize,
    ) -> DropSplit;
    /// `pulse_out_backlog_excess()`.
    fn backlog_excess(
        &mut self,
        monitor: Self::Monitor,
        now_ns: u64,
        queued_usec: u64,
        target_usec: u64,
    ) -> u64;
    /// `os_gettime_ns()`.
    fn now_ns(&mut self) -> u64;
    /// `util_mul_div64()`.
    fn mul_div(&mut self, num: u64, mul: u64, div: u64) -> u64;

    /// `pulseaudio_monitor_grow()`.
    fn grow(&mut self, queued: usize, tlength: u32) -> bool;
    /// `pulseaudio_monitor_uncork()`.
    fn uncork(&mut self, queued: usize, tlength: u32) -> bool;
    /// `pulseaudio_monitor_write_more()`.
    fn write_more(&mut self, queued: usize) -> bool;
    /// `pulseaudio_monitor_write_short()`.
    fn write_short(&mut self, asked: usize, queued: usize) -> bool;
    /// `pulseaudio_monitor_playback_idle()`.
    fn playback_idle(&mut self, activate_refs: i64) -> bool;
    /// `pulseaudio_monitor_playback_bytes()`.
    fn playback_bytes(&mut self, bytes_per_frame: u64, frames: u32) -> usize;
    /// `pulseaudio_monitor_needs_volume()`.
    fn needs_volume(&mut self, volume: f32) -> bool;
    /// `pulseaudio_monitor_sink_result()`.
    fn sink_result(&mut self, eol: i32) -> SinkResult;
    /// `pulseaudio_monitor_has_device()`.
    fn has_device(&mut self, id: Option<&[u8]>) -> bool;
    /// `pulseaudio_monitor_self_monitor_check()`.
    fn self_monitor_check(&mut self, output_flags: u32) -> bool;
    /// `pulseaudio_monitor_is_default()`.
    fn is_default(&mut self, id: Option<&[u8]>) -> bool;
    /// `pulseaudio_monitor_fallback()`.
    fn fallback_sink(&mut self, format: i32, id: Option<&[u8]>) -> bool;
    /// `pulseaudio_monitor_sink_named()`.
    fn sink_named(&mut self, device: Option<&[u8]>) -> bool;
    /// `pulseaudio_monitor_format_invalid()`.
    fn format_invalid(&mut self, format: i32) -> bool;
    /// `pulseaudio_monitor_event_queued()`.
    fn event_queued(&mut self, event: u32) -> bool;
    /// `pulseaudio_monitor_context_good()`.
    fn context_state_good(&mut self, state: u32) -> bool;
    /// `pulseaudio_monitor_last()`.
    fn last_monitor(&mut self, count: usize) -> bool;
    /// `pulseaudio_monitor_reset_on_sink_event()`.
    fn reset_on_sink_event(
        &mut self,
        event: u32,
        event_idx: u32,
        sink_idx: u32,
        fallback: bool,
    ) -> bool;
    /// `pulseaudio_monitor_sink_format()`.
    fn sink_format(&mut self, format: i32) -> i32;
    /// `pulseaudio_monitor_sink_channels()`.
    fn sink_channels(&mut self, channels: u8) -> u8;

    /// `pa_stream_is_corked()`: 1 corked, 0 not, negative while the stream is
    /// not ready (still connecting, or failed).
    fn stream_is_corked(&mut self, monitor: Self::Monitor) -> i32;
    /// `pa_stream_get_state()` is `PA_STREAM_FAILED` or `PA_STREAM_TERMINATED`.
    fn stream_failed(&mut self, monitor: Self::Monitor) -> bool;
    /// `pa_stream_cork()`, releasing the operation it returns (#7888).
    fn stream_cork(&mut self, monitor: Self::Monitor, cork: bool);
    /// `pa_stream_begin_write()`; `None` when it fails.
    fn begin_write(&mut self, monitor: Self::Monitor, queued: usize) -> Option<Self::Write>;
    /// `write->bytes`.
    fn write_bytes(&mut self, write: Self::Write) -> usize;
    /// `pa_stream_cancel_write()`.
    fn cancel_write(&mut self, write: Self::Write);
    /// `deque_pop_front()` and `pa_stream_write()`.
    fn write_data(&mut self, write: Self::Write, bytes: usize);
    /// `bfree(write)`.
    fn free_write(&mut self, write: Self::Write);
    /// `deque_pop_front(&monitor->new_data, data, bytes)`.
    fn deque_pop(&mut self, monitor: Self::Monitor, bytes: usize);
    /// `deque_free(&monitor->new_data)`.
    fn deque_free(&mut self, monitor: Self::Monitor);

    /// `struct pulse_out_playback *pulse_out_playback_create(monitor)`.
    fn playback_create(&mut self, monitor: Self::Monitor) -> Self::Playback;
    /// `bfree(playback)`.
    fn playback_destroy(&mut self, playback: Self::Playback);
    /// `pthread_mutex_lock(&monitor->playback_mutex)`.
    fn playback_lock(&mut self, monitor: Self::Monitor);
    /// `pthread_mutex_trylock()`.
    fn playback_try_lock(&mut self, monitor: Self::Monitor) -> bool;
    /// `pthread_mutex_unlock()`.
    fn playback_unlock(&mut self, monitor: Self::Monitor);
    /// `os_atomic_load_long(&source->activate_refs)`.
    fn activate_refs(&mut self, source: Self::Source) -> i64;
    /// `source->user_volume`.
    fn user_volume(&mut self, source: Self::Source) -> f32;
    /// `audio_resampler_resample()`.
    fn resample(&mut self, playback: Self::Playback, audio: &Audio) -> bool;
    /// `playback->frames`.
    fn playback_frames(&mut self, playback: Self::Playback) -> u32;
    /// `pulseaudio_monitor_process_volume()`.
    fn playback_volume(&mut self, playback: Self::Playback, volume: f32);
    /// `deque_push_back(&monitor->new_data, playback->resample_data[0], bytes)`.
    fn playback_push(&mut self, playback: Self::Playback, bytes: usize);

    /// `pulseaudio_get_server_info(cb, monitor)`.
    fn get_server_info(&mut self, monitor: Self::Monitor) -> i32;
    /// `pulseaudio_get_sink_info(cb, device, monitor)`.
    fn get_sink_info(&mut self, monitor: Self::Monitor, device: Option<&[u8]>) -> i32;
    /// The index of the sink of this name, [`INVALID_INDEX`] if there is none,
    /// or `None` when the server did not answer.
    fn find_sink(&mut self, device: Option<&[u8]>) -> Option<u32>;
    /// `info->server_name`.
    fn server_name(&mut self, info: Self::Info) -> Option<Vec<u8>>;
    /// `info->server_version`.
    fn server_version(&mut self, info: Self::Info) -> Option<Vec<u8>>;
    /// `info->sample_spec.format`.
    fn sink_info_format(&mut self, info: Self::Info) -> i32;
    /// `info->sample_spec.rate`.
    fn sink_info_rate(&mut self, info: Self::Info) -> u32;
    /// `info->sample_spec.channels`.
    fn sink_info_channels(&mut self, info: Self::Info) -> u8;
    /// `info->index`.
    fn sink_info_index(&mut self, info: Self::Info) -> u32;
    /// `pa_sample_format_to_string()`.
    fn sample_format_name(&mut self, format: i32) -> Option<Vec<u8>>;

    /// `pthread_mutex_init_value(&monitor->playback_mutex)`.
    fn init_mutex(&mut self, monitor: Self::Monitor);
    /// Copies `obs->audio.monitoring_device_id` under `monitoring_mutex`.
    fn monitoring_device_id(&mut self) -> Option<Vec<u8>>;
    /// Under `monitoring_mutex`, whether the current monitoring device id is
    /// exactly `id` (NULL only matches NULL; bytes are compared verbatim).
    fn device_id_is_current(&mut self, id: Option<&[u8]>) -> bool;
    /// `source->info.output_flags`.
    fn source_output_flags(&mut self, source: Self::Source) -> u32;
    /// `obs_source_get_settings()`.
    fn source_settings(&mut self, source: Self::Source) -> Self::Settings;
    /// `obs_data_get_string(settings, "device_id")`.
    fn settings_device_id(&mut self, settings: Self::Settings) -> Option<Vec<u8>>;
    /// `obs_data_release()`.
    fn release_settings(&mut self, settings: Self::Settings);
    /// `obs_source_get_ref(source)`: `None` for a source on its way out.
    fn source_get_ref(&mut self, source: Self::Source) -> Option<Self::Source>;
    /// `obs_source_release(source)`.
    fn source_release(&mut self, source: Self::Source);
    /// Adds a monitor `audio_monitor_reset()` noted, with its opening and a
    /// source reference, to the file-scope list. With the monitors' lock
    /// held.
    fn note_reset(&mut self, monitor: Self::Monitor, opening: u64, source: Self::Source);
    /// Takes that list, emptying it. With the monitors' lock held.
    fn take_resets(&mut self) -> Vec<(Self::Monitor, u64, Self::Source)>;
    /// `devices_match()`.
    fn devices_match(&mut self, id1: Option<&[u8]>, id2: Option<&[u8]>) -> bool;
    /// `pulseaudio_init()`.
    fn init_context(&mut self);
    /// `pa_sample_spec_valid()`.
    fn sample_spec_valid(&mut self, monitor: Self::Monitor) -> bool;
    /// `audio_resampler_create()`.
    fn create_resampler(&mut self, monitor: Self::Monitor) -> bool;
    /// `audio_resampler_destroy(monitor->resampler)`.
    fn destroy_resampler(&mut self, monitor: Self::Monitor);
    /// `pulseaudio_stream_new()`.
    fn create_stream(&mut self, monitor: Self::Monitor) -> bool;
    /// `monitor->attr` is prepared for `connect_playback()`.
    fn prepare_attr(&mut self, monitor: Self::Monitor);
    /// `pulseaudio_unref()`.
    fn unref_context(&mut self);
    /// `pulseaudio_lock()`.
    fn context_lock(&mut self);
    /// `pulseaudio_unlock()`.
    fn context_unlock(&mut self);
    /// `pulseaudio_signal(0)`.
    fn context_signal(&mut self);
    /// `pulseaudio_context_good()`.
    fn context_good(&mut self) -> bool;
    /// `pulseaudio_set_context_failed_callback(on_context_failed)`.
    fn set_failed_callback(&mut self);
    /// `pulseaudio_subscribe_sinks(on_sink_event, NULL)`.
    fn subscribe_sinks(&mut self);
    /// `pa_stream_disconnect()`: `false` when libpulse refuses, as it does
    /// while the server is still creating the stream.
    fn stream_disconnect(&mut self, monitor: Self::Monitor) -> bool;
    /// `pa_stream_set_state_callback()` with a callback that disconnects the
    /// stream as soon as the server has created it.
    fn stream_disconnect_when_ready(&mut self, monitor: Self::Monitor);
    /// `pulseaudio_write_callback(stream, NULL, NULL)`.
    fn stream_clear_write_callback(&mut self, monitor: Self::Monitor);
    /// `pa_stream_unref()`.
    fn stream_unref(&mut self, monitor: Self::Monitor);
    /// `pa_stream_get_context()` then `pa_context_get_state()`.
    fn stream_context_state(&mut self, monitor: Self::Monitor) -> Option<u32>;
    /// `pulseaudio_connect_playback()`.
    fn connect_playback(
        &mut self,
        monitor: Self::Monitor,
        device: Option<&[u8]>,
        fallback: bool,
        id: Option<&[u8]>,
    ) -> i32;

    /// `pthread_mutex_lock(&sink_event_mutex)`.
    fn sink_lock(&mut self);
    /// `pthread_mutex_unlock(&sink_event_mutex)`.
    fn sink_unlock(&mut self);
    /// `sink_event_queue != NULL`.
    fn has_queue(&mut self) -> bool;
    /// `sink_event_queue = os_task_queue_create()`.
    fn create_queue(&mut self);
    /// Takes `sink_event_queue` and leaves NULL.
    fn take_queue(&mut self) -> Option<Self::Queue>;
    /// `os_task_queue_destroy(queue)`.
    fn destroy_queue(&mut self, queue: Option<Self::Queue>);
    /// `struct sink_event *ev = bmalloc(...)`.
    fn event_new(&mut self, event: u32, idx: u32) -> Self::Event;
    /// `ev->event`.
    fn event_type(&mut self, event: Self::Event) -> u32;
    /// `ev->idx`.
    fn event_index(&mut self, event: Self::Event) -> u32;
    /// `bfree(ev)`.
    fn free_event(&mut self, event: Self::Event);
    /// `os_task_queue_queue_task(queue, handle_sink_event, ev)`.
    fn queue_sink_event(&mut self, event: Self::Event);
    /// `os_task_queue_queue_task(queue, handle_server_lost, NULL)`.
    fn queue_server_lost(&mut self);
    /// `server_lost_queued`.
    fn server_lost_queued(&mut self) -> bool;
    /// Set `server_lost_queued`.
    fn set_server_lost_queued(&mut self, queued: bool);
    /// `server_lost_delay_ms`.
    fn server_lost_delay(&mut self) -> u32;
    /// Set `server_lost_delay_ms`.
    fn set_server_lost_delay(&mut self, delay_ms: u32);
    /// `os_task_queue_queue_task(queue, handle_stream_lost, NULL)`.
    fn queue_stream_lost(&mut self);
    /// `stream_lost_retry_ns`.
    fn stream_lost_retry(&mut self) -> u64;
    /// Set `stream_lost_retry_ns`.
    fn set_stream_lost_retry(&mut self, retry_ns: u64);
    /// `os_sleep_ms()`.
    fn sleep_ms(&mut self, ms: u32);
    /// `obs_reset_audio_monitoring()`.
    fn reset_audio_monitoring(&mut self);
    /// `pthread_mutex_lock(&obs->audio.monitoring_mutex)`.
    fn monitors_lock(&mut self);
    /// `pthread_mutex_unlock(&obs->audio.monitoring_mutex)`.
    fn monitors_unlock(&mut self);
    /// `obs->audio.monitors.num`.
    fn monitor_count(&mut self) -> usize;
    /// `obs->audio.monitors.array[index]`.
    fn monitor_at(&mut self, index: usize) -> Self::Monitor;
    /// Under `monitoring_mutex`, pushes `monitor` only while the current
    /// monitoring device id is exactly `id`.
    fn register_monitor_if_current(&mut self, monitor: Self::Monitor, id: Option<&[u8]>) -> bool;
    /// `da_erase_item(obs->audio.monitors, &monitor)`.
    fn unregister_monitor(&mut self, monitor: Self::Monitor);
    /// `obs_source_add_audio_capture_callback()`.
    fn add_capture_callback(&mut self, monitor: Self::Monitor);
    /// `obs_source_remove_audio_capture_callback()`.
    fn remove_capture_callback(&mut self, monitor: Self::Monitor);

    /// `blog(LOG_INFO, "pulse-am: Server name: '%s %s'", ...)`.
    fn log_server(&mut self, name: Option<&[u8]>, version: Option<&[u8]>);
    /// `blog(LOG_INFO, "pulse-am: Audio format: ...")`.
    fn log_sink_format(&mut self, format: Option<&[u8]>, rate: u32, channels: u8);
    /// `blog(LOG_INFO, "pulse-am: Sample format ...")`.
    fn log_format_unsupported(&mut self, from: Option<&[u8]>, to: Option<&[u8]>);
    /// `blog(LOG_INFO, "pulse-am: ... channels ...")`.
    fn log_channels_unsupported(&mut self, from: u8, to: u8);
    /// `blog(LOG_INFO, "pulse-am: Monitoring ... behind ...")`.
    fn log_dropped(&mut self, device: Option<&[u8]>, behind_ms: u64, dropped_ms: u64);
    /// `blog(LOG_INFO, "pulse-am: Stopped Monitoring ...")`.
    fn log_stopped(&mut self, device: Option<&[u8]>);
    /// `blog(LOG_INFO, "pulse-am: Got ... packets ...")`.
    fn log_counts(&mut self, packets: u64, frames: u64);
    /// `blog(LOG_INFO, "pulse-am: Prevented feedback-loop ...")`.
    fn log_feedback(&mut self, device: Option<&[u8]>);
    /// `blog(LOG_ERROR, "pulse-am: Unable to get server info !")`.
    fn log_no_server_info(&mut self);
    /// `blog(LOG_ERROR, "pulse-am: Unable to get sink info !")`.
    fn log_no_sink_info(&mut self);
    /// `blog(LOG_WARNING, "pulse-am: ... is not available ...")`.
    fn log_fallback(&mut self, device: Option<&[u8]>);
    /// `blog(LOG_ERROR, "pulse-am: An error occurred while getting the source info!")`.
    fn log_invalid_source_info(&mut self);
    /// `blog(LOG_ERROR, "pulse-am: Sample spec is not valid")`.
    fn log_invalid_spec(&mut self);
    /// `blog(LOG_WARNING, "pulse-am: %s: Failed to create resampler")`.
    fn log_resampler_failed(&mut self, func: &[u8]);
    /// `blog(LOG_ERROR, "pulse-am: Unable to create stream")`.
    fn log_no_stream(&mut self);
    /// `blog(LOG_ERROR, "pulse-am: Unable to connect to stream")`.
    fn log_no_connect(&mut self);
    /// `blog(LOG_INFO, "pulse-am: Started Monitoring ...")`.
    fn log_started(&mut self, device: Option<&[u8]>, fallback: bool);
    /// `blog(LOG_INFO, "pulse-am: Lost the connection ...")`.
    fn log_server_lost(&mut self);
    /// `blog(LOG_INFO, "pulse-am: The monitoring stream ... failed ...")`.
    fn log_stream_lost(&mut self, device: Option<&[u8]>);
}

/// `bytes_per_sec()`: the stream's byte rate.
#[must_use]
pub fn bytes_per_sec<H: Host>(host: &mut H, monitor: H::Monitor) -> u64 {
    let bytes_per_frame = host.bytes_per_frame(monitor);
    bytes_per_frame.wrapping_mul(host.samples_per_sec(monitor))
}

/// `drop_backlog()`: drops what a stall left queued.
pub fn drop_backlog<H: Host>(host: &mut H, monitor: H::Monitor) {
    let Some(timing) = host.timing(monitor) else {
        return;
    };
    if !timing.valid || timing.write_index_corrupt || timing.read_index_corrupt {
        return;
    }

    let rate = bytes_per_sec(host, monitor);
    let queued_size = host.queued_size(monitor);
    let queued = host.queued_bytes(
        timing.write_index,
        timing.read_index,
        if timing.playing { timing.age_usec } else { 0 },
        rate,
        queued_size,
    );

    let attr_tlength = host.attr_tlength(monitor);
    let tlength = if timing.has_attr && timing.attr_tlength > attr_tlength {
        timing.attr_tlength
    } else {
        attr_tlength
    };

    let now_ns = host.now_ns();
    let queued_ns = host.mul_div(queued, 1_000_000, rate);
    let tlength_ns = host.mul_div(u64::from(tlength), 1_000_000, rate);
    let excess = host.backlog_excess(monitor, now_ns, queued_ns, tlength_ns);
    if excess == 0 {
        return;
    }

    let bytes_per_frame = host.bytes_per_frame(monitor);
    let queued_size = host.queued_size(monitor);
    let drop = host.drop_split(excess, rate, bytes_per_frame, queued_size);
    host.deque_pop(monitor, drop.unwritten);
    host.add_rewind(monitor, drop.rewind);

    let behind_ms = host.mul_div(queued, 1000, rate);
    let dropped_ms = excess / 1000;
    let device = host.device(monitor);
    host.log_dropped(device.as_deref(), behind_ms, dropped_ms);
}

/// `do_stream_write()`: grows the server buffer, uncorks the stream and
/// writes what is queued.
pub fn do_stream_write<H: Host>(host: &mut H, monitor: H::Monitor) {
    host.context_lock();
    host.playback_lock(monitor);

    let queued_size = host.queued_size(monitor);
    let attr_tlength = host.attr_tlength(monitor);
    if host.grow(queued_size, attr_tlength) {
        host.grow_buffer_attr(monitor);
        host.set_buffer_attr(monitor);
    }

    let corked = host.stream_is_corked(monitor);
    if corked < 0 && host.stream_failed(monitor) {
        // Nothing plays this audio any more.
        let queued_size = host.queued_size(monitor);
        host.deque_pop(monitor, queued_size);
        on_stream_lost(host);
        host.playback_unlock(monitor);
        host.context_unlock();
        return;
    }

    if corked != 0 {
        let queued_size = host.queued_size(monitor);
        let attr_tlength = host.attr_tlength(monitor);
        if host.uncork(queued_size, attr_tlength) {
            host.stream_cork(monitor, false);
        } else {
            host.playback_unlock(monitor);
            host.context_unlock();
            return;
        }
    }

    drop_backlog(host, monitor);

    loop {
        let queued_size = host.queued_size(monitor);
        if !host.write_more(queued_size) {
            break;
        }
        let queued_size = host.queued_size(monitor);
        let Some(write) = host.begin_write(monitor, queued_size) else {
            break;
        };

        let bytes = host.write_bytes(write);
        let queued_size = host.queued_size(monitor);
        if host.write_short(bytes, queued_size) {
            host.cancel_write(write);
            host.free_write(write);
            break;
        }

        host.write_data(write, bytes);
        host.free_write(write);
    }

    host.playback_unlock(monitor);
    host.context_unlock();
}

/// `on_audio_playback()`: resamples one captured packet, applies the source
/// volume and queues it for `do_stream_write()`.
pub fn on_audio_playback<H: Host>(
    host: &mut H,
    monitor: H::Monitor,
    source: H::Source,
    audio: &Audio,
) {
    let playback = host.playback_create(monitor);
    let volume = host.user_volume(source);

    if !host.playback_try_lock(monitor) {
        host.playback_destroy(playback);
        return;
    }

    let activate_refs = host.activate_refs(source);
    if !host.playback_idle(activate_refs) && host.resample(playback, audio) {
        let frames = host.playback_frames(playback);
        let bytes_per_frame = host.bytes_per_frame(monitor);
        let bytes = host.playback_bytes(bytes_per_frame, frames);

        if host.needs_volume(volume) {
            host.playback_volume(playback, volume);
        }

        host.playback_push(playback, bytes);
        host.count_packet(monitor, frames);
    }

    host.playback_unlock(monitor);
    host.playback_destroy(playback);
    do_stream_write(host, monitor);
}

/// `pulseaudio_server_info()`: logs the server and wakes the wrapper.
pub fn server_info<H: Host>(host: &mut H, info: Option<H::Info>) {
    let (name, version) = match info {
        Some(info) => (host.server_name(info), host.server_version(info)),
        None => (None, None),
    };
    host.log_server(name.as_deref(), version.as_deref());
    host.context_signal();
}

/// `pulseaudio_sink_info()`: adopts the sink's format and channel count.
pub fn sink_info<H: Host>(host: &mut H, monitor: H::Monitor, info: Option<H::Info>, eol: i32) {
    match host.sink_result(eol) {
        SinkResult::Error => {
            host.set_format(monitor, SAMPLE_INVALID);
            host.context_signal();
            return;
        }
        SinkResult::End => {
            host.context_signal();
            return;
        }
        SinkResult::Info => {}
    }

    let Some(info) = info else {
        host.context_signal();
        return;
    };

    let raw_format = host.sink_info_format(info);
    let rate = host.sink_info_rate(info);
    let raw_channels = host.sink_info_channels(info);
    let format_name = host.sample_format_name(raw_format);
    host.log_sink_format(format_name.as_deref(), rate, raw_channels);

    let format = host.sink_format(raw_format);
    if format != raw_format {
        let from = host.sample_format_name(raw_format);
        let to = host.sample_format_name(format);
        host.log_format_unsupported(from.as_deref(), to.as_deref());
    }

    let channels = host.sink_channels(raw_channels);
    if channels != raw_channels {
        host.log_channels_unsupported(raw_channels, channels);
    }

    host.set_format(monitor, format);
    let index = host.sink_info_index(info);
    host.set_sink_fields(monitor, index, rate, channels);
    host.context_signal();
}

/// `pulseaudio_stop_playback()`: disconnects and drops the stream, then logs
/// the packet counts.
pub fn stop_playback<H: Host>(host: &mut H, monitor: H::Monitor) {
    if host.has_stream(monitor) {
        host.context_lock();
        // The server is still creating the stream: it would stay there with
        // no owner.
        if !host.stream_disconnect(monitor) {
            host.stream_disconnect_when_ready(monitor);
        }
        host.context_unlock();

        host.stream_clear_write_callback(monitor);

        host.context_lock();
        host.stream_unref(monitor);
        host.context_unlock();
        host.set_stream_none(monitor);
    }

    let device = host.device(monitor);
    host.log_stopped(device.as_deref());
    let packets = host.packets(monitor);
    let frames = host.frames(monitor);
    host.log_counts(packets, frames);
    host.clear_counts(monitor);
}

/// `audio_monitor_init()`: snapshots the monitoring device id under the
/// monitoring lock, then opens with that copy.
pub fn init<H: Host>(host: &mut H, monitor: H::Monitor, source: H::Source) -> bool {
    let id = host.monitoring_device_id();
    init_with_id(host, monitor, source, id.as_deref())
}

/// `audio_monitor_init()` with the monitoring device id already copied.
fn init_with_id<H: Host>(
    host: &mut H,
    monitor: H::Monitor,
    source: H::Source,
    id: Option<&[u8]>,
) -> bool {
    host.init_mutex(monitor);
    host.set_source(monitor, source);

    let Some(id) = id else {
        return false;
    };
    if !host.has_device(Some(id)) {
        return false;
    }

    let output_flags = host.source_output_flags(source);
    if host.self_monitor_check(output_flags) {
        let settings = host.source_settings(source);
        let s_dev_id = host.settings_device_id(settings);
        let matched = host.devices_match(s_dev_id.as_deref(), Some(id));
        host.release_settings(settings);

        if matched {
            host.set_ignore(monitor, true);
            host.log_feedback(s_dev_id.as_deref());
            return true;
        }
    }

    host.init_context();

    if host.is_default(Some(id)) {
        host.set_default_device(monitor);
    } else {
        host.set_device(monitor, id);
    }

    if host.device(monitor).is_none() {
        return false;
    }

    if host.get_server_info(monitor) < 0 {
        host.log_no_server_info();
        return false;
    }

    let device = host.device(monitor);
    if host.get_sink_info(monitor, device.as_deref()) < 0 {
        host.log_no_sink_info();
        return false;
    }

    let format = host.format(monitor);
    if host.fallback_sink(format, Some(id)) {
        let device = host.device(monitor);
        host.log_fallback(device.as_deref());
        host.free_device(monitor);
        host.set_default_device(monitor);
        host.set_fallback(monitor, true);

        let device = host.device(monitor);
        if !host.sink_named(device.as_deref()) || host.get_sink_info(monitor, device.as_deref()) < 0
        {
            host.log_no_sink_info();
            return false;
        }
    }

    let format = host.format(monitor);
    if host.format_invalid(format) {
        host.log_invalid_source_info();
        return false;
    }

    if !host.sample_spec_valid(monitor) {
        host.log_invalid_spec();
        return false;
    }

    if !host.create_resampler(monitor) {
        host.log_resampler_failed(b"audio_monitor_init");
        return false;
    }

    host.set_speakers(monitor);
    host.set_frame_size(monitor);

    if !host.create_stream(monitor) {
        host.log_no_stream();
        return false;
    }

    host.prepare_attr(monitor);

    let device = host.device(monitor);
    let fallback = host.fallback(monitor);
    if host.connect_playback(monitor, device.as_deref(), fallback, Some(id)) < 0 {
        stop_playback(host, monitor);
        host.log_no_connect();
        return false;
    }

    sink_events_start(host);
    let device = host.device(monitor);
    let fallback = host.fallback(monitor);
    host.log_started(device.as_deref(), fallback);
    true
}

/// `handle_sink_event()`: resets every monitor whose sink event matters.
pub fn handle_sink_event<H: Host>(host: &mut H, event: H::Event) {
    let mut reopens = Vec::new();
    host.monitors_lock();
    let mut index = 0;
    while index < host.monitor_count() {
        let monitor = host.monitor_at(index);
        index += 1;
        if host.ignore(monitor) {
            continue;
        }

        let sink_idx = if host.has_stream(monitor) {
            host.sink_idx(monitor)
        } else {
            INVALID_INDEX
        };
        let event_type = host.event_type(event);
        let event_index = host.event_index(event);
        let fallback = host.fallback(monitor);
        if host.reset_on_sink_event(event_type, event_index, sink_idx, fallback) {
            reopens.extend(reopen_note(host, monitor));
        }
    }
    host.monitors_unlock();

    reopen_noted(host, reopens, true);
    host.free_event(event);
}

/// `on_sink_event()`: queues a sink event for `handle_sink_event()`.
pub fn on_sink_event<H: Host>(host: &mut H, event_type: u32, index: u32) {
    if !host.event_queued(event_type) {
        return;
    }

    host.sink_lock();
    if host.has_queue() {
        let event = host.event_new(event_type, index);
        host.queue_sink_event(event);
    }
    host.sink_unlock();
}

/// `sink_events_stopped()`: whether the queue is gone.
pub fn sink_events_stopped<H: Host>(host: &mut H) -> bool {
    host.sink_lock();
    let stopped = !host.has_queue();
    host.sink_unlock();
    stopped
}

/// `handle_server_lost()`: waits out the backoff, then resets monitoring.
pub fn handle_server_lost<H: Host>(host: &mut H) {
    let mut waited = 0_u32;
    while waited < host.server_lost_delay() {
        if sink_events_stopped(host) {
            return;
        }
        host.sleep_ms(SERVER_LOST_SLEEP_MS);
        waited = waited.wrapping_add(SERVER_LOST_SLEEP_MS);
    }
    if sink_events_stopped(host) {
        return;
    }

    host.sink_lock();
    host.set_server_lost_queued(false);
    host.sink_unlock();

    host.log_server_lost();
    host.reset_audio_monitoring();

    if host.context_good() {
        host.set_server_lost_delay(SERVER_LOST_FIRST_DELAY_MS);
    } else {
        let delay = host.server_lost_delay().wrapping_mul(2);
        host.set_server_lost_delay(if delay > SERVER_LOST_MAX_DELAY_MS {
            SERVER_LOST_MAX_DELAY_MS
        } else {
            delay
        });
    }
}

/// `on_context_failed()`: queues one reconnect pass.
pub fn on_context_failed<H: Host>(host: &mut H) {
    host.sink_lock();
    if host.has_queue() && !host.server_lost_queued() {
        host.set_server_lost_queued(true);
        host.queue_server_lost();
    }
    host.sink_unlock();
}

/// `handle_stream_lost()`: opens every failed stream again. A monitor without a
/// replacement stays as it is, and its next audio asks for another pass.
pub fn handle_stream_lost<H: Host>(host: &mut H) {
    // A lost server takes every stream with it: `handle_server_lost()`'s.
    if !host.context_good() {
        return;
    }

    let mut reopens = Vec::new();
    host.monitors_lock();
    let mut index = 0;
    while index < host.monitor_count() {
        let monitor = host.monitor_at(index);
        index += 1;
        if host.ignore(monitor) || !host.has_stream(monitor) {
            continue;
        }

        host.context_lock();
        let failed = host.stream_failed(monitor);
        host.context_unlock();
        if !failed {
            continue;
        }

        let device = host.device(monitor);
        host.log_stream_lost(device.as_deref());
        reopens.extend(reopen_note(host, monitor));
    }
    host.monitors_unlock();

    reopen_noted(host, reopens, false);
}

/// `on_stream_lost()`: queues one pass, at most one per
/// [`STREAM_LOST_RETRY_NS`]. Called with the context locked.
pub fn on_stream_lost<H: Host>(host: &mut H) {
    host.sink_lock();
    let now_ns = host.now_ns();
    if host.has_queue() && now_ns >= host.stream_lost_retry() {
        host.set_stream_lost_retry(now_ns.wrapping_add(STREAM_LOST_RETRY_NS));
        host.queue_stream_lost();
    }
    host.sink_unlock();
}

/// `sink_events_create_queue()`: creates the queue unless there is one.
fn sink_events_create_queue<H: Host>(host: &mut H) {
    host.sink_lock();
    if !host.has_queue() {
        host.create_queue();
    }
    host.sink_unlock();
}

/// `sink_events_start()`: creates the queue and subscribes to sink events.
pub fn sink_events_start<H: Host>(host: &mut H) {
    sink_events_create_queue(host);

    host.set_failed_callback();
    host.subscribe_sinks();
}

/// `sink_events_take_queue()`: takes the queue and clears the backoff. The
/// caller destroys the queue, without the monitors lock: its tasks take it.
fn sink_events_take_queue<H: Host>(host: &mut H) -> Option<H::Queue> {
    host.sink_lock();
    let queue = host.take_queue();
    // A pass that never ran must not keep the next queue from getting one.
    host.set_server_lost_queued(false);
    host.set_server_lost_delay(SERVER_LOST_FIRST_DELAY_MS);
    host.set_stream_lost_retry(0);
    host.sink_unlock();
    queue
}

/// Takes the queue and destroys it.
pub fn sink_events_stop<H: Host>(host: &mut H) {
    let queue = sink_events_take_queue(host);
    host.destroy_queue(queue);
}

/// `audio_monitor_init_final()`: adds the capture callback.
pub fn init_final<H: Host>(host: &mut H, monitor: H::Monitor) {
    if host.ignore(monitor) {
        return;
    }
    host.add_capture_callback(monitor);
}

/// `audio_monitor_free()`: releases everything the monitor owns.
pub fn free<H: Host>(host: &mut H, monitor: H::Monitor) {
    if host.ignore(monitor) {
        return;
    }

    if host.source(monitor).is_some() {
        host.remove_capture_callback(monitor);
    }

    host.destroy_resampler(monitor);
    host.deque_free(monitor);

    if host.has_stream(monitor) {
        stop_playback(host, monitor);
    }
    host.unref_context();
    host.free_device(monitor);
}

/// `audio_monitor_create()`: opens a monitor on the monitoring device current
/// when it is registered, or `None` when the device keeps changing.
pub fn create<H: Host>(host: &mut H, source: H::Source) -> Option<H::Monitor> {
    for _ in 0..MAX_MONITOR_CREATE_ATTEMPTS {
        let monitor = host.new_monitor();
        let id = host.monitoring_device_id();

        if !init_with_id(host, monitor, source, id.as_deref()) {
            let changed = !host.device_id_is_current(id.as_deref());
            free(host, monitor);
            host.release_monitor(monitor);
            if changed {
                continue;
            }
            return None;
        }

        let out = host.duplicate_monitor(monitor);
        host.release_monitor(monitor);

        host.monitors_lock();
        let registered = host.register_monitor_if_current(out, id.as_deref());
        let mut lookup = None;
        let opening = if registered {
            // The last monitor may have left with the queue since the stream
            // was opened (#7905).
            if !host.ignore(out) {
                sink_events_create_queue(host);
                // Before the lock is released: a reset adds the callback too.
                init_final(host, out);
                lookup = Some(if host.fallback(out) {
                    (id.clone(), INVALID_INDEX)
                } else {
                    (host.device(out), host.sink_idx(out))
                });
            }
            host.opening(out)
        } else {
            0
        };
        host.monitors_unlock();

        if !registered {
            free(host, out);
            host.release_monitor(out);
            continue;
        }

        if let Some((device, opened_for)) = lookup {
            reopen_if_sink_changed(host, out, opening, device.as_deref(), opened_for);
        }
        return Some(out);
    }
    None
}

/// `reopen_if_sink_changed()`: no sink event reaches a monitor that is not
/// listed yet, and the server opens a stream for a missing sink on the default
/// one without a word. So a monitor that is listed now looks once whether the
/// sink still has the index it was opened for, and a fallback whether the
/// chosen sink is back (#7931).
///
/// Without the monitors' lock, since the server may not answer: until the lock
/// is taken again and the opening is found on the list, the monitor may be
/// reset or gone.
fn reopen_if_sink_changed<H: Host>(
    host: &mut H,
    monitor: H::Monitor,
    opening: u64,
    device: Option<&[u8]>,
    opened_for: u32,
) {
    if host
        .find_sink(device)
        .is_none_or(|index| index == opened_for)
    {
        return;
    }

    host.monitors_lock();
    let reopen = monitor_listed(host, monitor, opening)
        .then(|| reopen_note(host, monitor))
        .flatten();
    host.monitors_unlock();

    reopen_noted(host, reopen, true);
}

/// A listed monitor to open again once the monitors' lock is released, with a
/// reference to its source (#7981).
struct Reopen<H: Host> {
    monitor: H::Monitor,
    opening: u64,
    source: H::Source,
}

/// Whether this opening of `monitor` is still on the list. With the monitors'
/// lock held.
fn monitor_listed<H: Host>(host: &mut H, monitor: H::Monitor, opening: u64) -> bool {
    let count = host.monitor_count();
    (0..count).any(|index| host.monitor_at(index) == monitor) && host.opening(monitor) == opening
}

/// `reopen_note()`: with the monitors' lock held, notes a listed monitor to
/// open again once the lock is released. A source on its way out is not
/// noted: its monitor goes with it.
fn reopen_note<H: Host>(host: &mut H, monitor: H::Monitor) -> Option<Reopen<H>> {
    let source = host.source(monitor)?;
    let source = host.source_get_ref(source)?;
    let opening = host.opening(monitor);
    Some(Reopen {
        monitor,
        opening,
        source,
    })
}

/// `stop_if_terminal()`: a failed replacement must not leave a terminal
/// stream's capture callback active. The empty monitor owns no reference.
fn stop_if_terminal<H: Host>(host: &mut H, monitor: H::Monitor) {
    if !host.has_stream(monitor) {
        return;
    }

    host.context_lock();
    let context_good = host
        .stream_context_state(monitor)
        .is_some_and(|state| host.context_state_good(state));
    host.context_unlock();

    if !context_good {
        let source = host.source(monitor);
        free(host, monitor);
        host.mark_ignored(monitor, source);
    }
}

/// `reopen_noted()`: opens the noted monitors again without the monitors'
/// lock: the server may not answer, and no other source could start or stop
/// monitoring meanwhile (#7981). The new stream is installed only if the same
/// opening is still listed; otherwise the monitor was reset, stopped or freed
/// in between, and the new stream is closed. With `reset`, a failure stops a
/// monitor whose stream is terminal ([`stop_if_terminal`]); without, the
/// monitor stays as it was.
fn reopen_noted<H: Host>(host: &mut H, reopens: impl IntoIterator<Item = Reopen<H>>, reset: bool) {
    for reopen in reopens {
        let new_monitor = host.new_monitor();
        let opened = init(host, new_monitor, reopen.source);

        host.monitors_lock();
        let monitor = reopen.monitor;
        let listed = monitor_listed(host, monitor, reopen.opening);
        if opened && listed {
            free(host, monitor);
            host.install_monitor(monitor, new_monitor);
            host.release_monitor(new_monitor);
            init_final(host, monitor);
        } else {
            free(host, new_monitor);
            host.release_monitor(new_monitor);
            if listed && reset {
                stop_if_terminal(host, monitor);
            }
        }
        host.monitors_unlock();

        host.source_release(reopen.source);
    }
}

/// `audio_monitor_reset()`: with the monitors' lock held, as
/// `obs_reset_audio_monitoring()` calls it, only notes the monitor.
/// [`reset_finish`] opens it again once the lock is released, since the
/// server may not answer (#7981). It gets a new opening first, so a reopen
/// still waiting from before (a sink event, a lost stream, possibly for the
/// old device) closes its stream instead of installing it over the reset's.
pub fn reset<H: Host>(host: &mut H, monitor: H::Monitor) {
    host.renumber(monitor);
    if let Some(reopen) = reopen_note(host, monitor) {
        host.note_reset(reopen.monitor, reopen.opening, reopen.source);
    }
}

/// `audio_monitor_reset_finish()`: without the monitors' lock, opens the
/// monitors [`reset`] noted again. One that was stopped, reset or freed
/// meanwhile gets its new stream closed; a failure is handled by
/// [`stop_if_terminal`], as before.
pub fn reset_finish<H: Host>(host: &mut H) {
    host.monitors_lock();
    let resets = host.take_resets();
    host.monitors_unlock();

    let reopens = resets.into_iter().map(|(monitor, opening, source)| Reopen {
        monitor,
        opening,
        source,
    });
    reopen_noted(host, reopens, true);
}

/// `audio_monitor_destroy()`: unregisters, stops the queue when last and
/// frees the monitor.
pub fn destroy<H: Host>(host: &mut H, monitor: Option<H::Monitor>) {
    let Some(monitor) = monitor else {
        return;
    };

    // Off the list first: the sink event queue and
    // `obs_reset_audio_monitoring()` reset every monitor on it, and would open
    // this one again while it is being freed (#7711).
    host.monitors_lock();
    host.unregister_monitor(monitor);
    let count = host.monitor_count();
    // Under the same lock as the count: a monitor registered after this must
    // not lose its queue.
    let queue = host
        .last_monitor(count)
        .then(|| sink_events_take_queue(host));
    host.monitors_unlock();

    free(host, monitor);

    if let Some(queue) = queue {
        host.destroy_queue(queue);
    }

    host.release_monitor(monitor);
}
