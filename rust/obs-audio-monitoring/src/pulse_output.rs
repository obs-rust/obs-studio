//! Safe core of `libobs/audio-monitoring/pulse/pulseaudio-output.c.h` (#7072):
//! the PulseAudio output monitor's lifecycle, capture callback, backlog
//! catch-up and sink-event reconnect.
//!
//! The monitor, its stream, resampler, deque, buffer attributes, playback
//! lock, the four file statics and every `pa_*`, libobs and task-queue call
//! stay C in `pulseaudio-output-adapter.c.h`. [`Host`] asks for each of those
//! steps where the C takes it; this module keeps the decisions and the order.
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

/// `PULSE_OUT_TASK_SINK_EVENT`: the sink-event task's kind.
pub const TASK_SINK_EVENT: i32 = 0;
/// `PULSE_OUT_TASK_SERVER_LOST`: the reconnect task's kind.
pub const TASK_SERVER_LOST: i32 = 1;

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
    type Monitor: Copy;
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
    /// `pa_stream_set_buffer_attr(monitor->stream, &monitor->attr, NULL, NULL)`.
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
    fn reset_on_sink_event(&mut self, event: u32, event_idx: u32, sink_idx: u32, fallback: bool) -> bool;
    /// `pulseaudio_monitor_sink_format()`.
    fn sink_format(&mut self, format: i32) -> i32;
    /// `pulseaudio_monitor_sink_channels()`.
    fn sink_channels(&mut self, channels: u8) -> u8;

    /// `pa_stream_is_corked()`.
    fn stream_is_corked(&mut self, monitor: Self::Monitor) -> bool;
    /// `pa_stream_cork()`.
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
    /// `obs->audio.monitoring_device_id`.
    fn monitoring_device_id(&mut self) -> Option<Vec<u8>>;
    /// `source->info.output_flags`.
    fn source_output_flags(&mut self, source: Self::Source) -> u32;
    /// `obs_source_get_settings()`.
    fn source_settings(&mut self, source: Self::Source) -> Self::Settings;
    /// `obs_data_get_string(settings, "device_id")`.
    fn settings_device_id(&mut self, settings: Self::Settings) -> Option<Vec<u8>>;
    /// `obs_data_release()`.
    fn release_settings(&mut self, settings: Self::Settings);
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
    /// `pa_stream_disconnect()`.
    fn stream_disconnect(&mut self, monitor: Self::Monitor);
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
    /// `da_push_back(obs->audio.monitors, &monitor)`.
    fn register_monitor(&mut self, monitor: Self::Monitor);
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
}

/// `bytes_per_sec()`: the stream's byte rate.
#[must_use]
pub fn bytes_per_sec<H: Host>(_host: &mut H, _monitor: H::Monitor) -> u64 {
    todo!()
}

/// `drop_backlog()`: drops what a stall left queued.
pub fn drop_backlog<H: Host>(_host: &mut H, _monitor: H::Monitor) {
    todo!()
}

/// `do_stream_write()`: grows the server buffer, uncorks the stream and
/// writes what is queued.
pub fn do_stream_write<H: Host>(_host: &mut H, _monitor: H::Monitor) {
    todo!()
}

/// `on_audio_playback()`: resamples one captured packet, applies the source
/// volume and queues it for `do_stream_write()`.
pub fn on_audio_playback<H: Host>(
    _host: &mut H,
    _monitor: H::Monitor,
    _source: H::Source,
    _audio: &Audio,
) {
    todo!()
}

/// `pulseaudio_server_info()`: logs the server and wakes the wrapper.
pub fn server_info<H: Host>(_host: &mut H, _info: Option<H::Info>) {
    todo!()
}

/// `pulseaudio_sink_info()`: adopts the sink's format and channel count.
pub fn sink_info<H: Host>(
    _host: &mut H,
    _monitor: H::Monitor,
    _info: Option<H::Info>,
    _eol: i32,
) {
    todo!()
}

/// `pulseaudio_stop_playback()`: disconnects and drops the stream, then logs
/// the packet counts.
pub fn stop_playback<H: Host>(_host: &mut H, _monitor: H::Monitor) {
    todo!()
}

/// `audio_monitor_init()`: opens the context, stream and sink subscription.
pub fn init<H: Host>(_host: &mut H, _monitor: H::Monitor, _source: H::Source) -> bool {
    todo!()
}

/// `handle_sink_event()`: resets every monitor whose sink event matters.
pub fn handle_sink_event<H: Host>(_host: &mut H, _event: H::Event) {
    todo!()
}

/// `on_sink_event()`: queues a sink event for `handle_sink_event()`.
pub fn on_sink_event<H: Host>(_host: &mut H, _event_type: u32, _index: u32) {
    todo!()
}

/// `sink_events_stopped()`: whether the queue is gone.
pub fn sink_events_stopped<H: Host>(_host: &mut H) -> bool {
    todo!()
}

/// `handle_server_lost()`: waits out the backoff, then resets monitoring.
pub fn handle_server_lost<H: Host>(_host: &mut H) {
    todo!()
}

/// `on_context_failed()`: queues one reconnect pass.
pub fn on_context_failed<H: Host>(_host: &mut H) {
    todo!()
}

/// `sink_events_start()`: creates the queue and subscribes to sink events.
pub fn sink_events_start<H: Host>(_host: &mut H) {
    todo!()
}

/// `sink_events_stop()`: destroys the queue and clears the backoff.
pub fn sink_events_stop<H: Host>(_host: &mut H) {
    todo!()
}

/// `audio_monitor_init_final()`: adds the capture callback.
pub fn init_final<H: Host>(_host: &mut H, _monitor: H::Monitor) {
    todo!()
}

/// `audio_monitor_free()`: releases everything the monitor owns.
pub fn free<H: Host>(_host: &mut H, _monitor: H::Monitor) {
    todo!()
}

/// `audio_monitor_create()`: opens a monitor and registers it.
pub fn create<H: Host>(_host: &mut H, _source: H::Source) -> Option<H::Monitor> {
    todo!()
}

/// `audio_monitor_reset()`: reopens a monitor in place.
pub fn reset<H: Host>(_host: &mut H, _monitor: H::Monitor) {
    todo!()
}

/// `audio_monitor_destroy()`: unregisters, stops the queue when last and
/// frees the monitor.
pub fn destroy<H: Host>(_host: &mut H, _monitor: Option<H::Monitor>) {
    todo!()
}
