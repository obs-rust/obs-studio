//! `oracle_*` build of `libobs/audio-monitoring/win32/wasapi-output.c.h`
//! (#6800): both halves of the file - the lifecycle with the IAudioClient3
//! probe its `audio_monitor_init_wasapi()` runs inline, and the playback path
//! `process_audio_delay()` and `on_audio_playback()` - over the fake COM host
//! of oracle/wasapi_output_windows.c: the unmodified C compiled with its
//! exported functions renamed, so it can link next to the Rust shims.
//!
//! One driver per half. The lifecycle driver runs one scenario and leaves the
//! trace of the calls it made and the fields of the monitor it built behind
//! for the parity test; the probe driver runs one
//! `audio_monitor_init_wasapi()` and leaves the probe's own trace, its log
//! line and its two `Initialize()` arguments; the playback driver runs one
//! packet through the callback and leaves the trace and the delay state.

use core::ffi::{c_char, c_int, c_longlong, c_uint};

unsafe extern "C" {
    /// Runs one `enum oracle_wasapi_scenario` from a clean host and leaves the
    /// trace and the recorded fields behind.
    pub fn oracle_wasapi_run(scenario: c_int);
    /// How many calls the scenario made.
    pub fn oracle_wasapi_trace_len() -> usize;
    /// The `index`th call; a NUL-terminated name.
    pub fn oracle_wasapi_trace_at(index: usize) -> *const c_char;

    /// `monitor->sample_rate`, or 0 without a monitor.
    pub fn oracle_wasapi_sample_rate() -> c_int;
    /// `monitor->channels`.
    pub fn oracle_wasapi_channels() -> c_int;
    /// `monitor->client != NULL`.
    pub fn oracle_wasapi_has_client() -> c_int;
    /// `monitor->render != NULL`.
    pub fn oracle_wasapi_has_render() -> c_int;
    /// `monitor->resampler != NULL`.
    pub fn oracle_wasapi_has_resampler() -> c_int;
    /// `monitor->ignore`.
    pub fn oracle_wasapi_ignored() -> c_int;
    /// `monitor->source_has_video`.
    pub fn oracle_wasapi_source_has_video() -> c_int;
    /// Whether the monitor's capture callback is on its source.
    pub fn oracle_wasapi_callback_added() -> c_int;
    /// `obs->audio.monitors.num`.
    pub fn oracle_wasapi_registered() -> c_int;
    /// `audio_monitor_create()` gave a monitor.
    pub fn oracle_wasapi_created() -> c_int;
    /// `monitor->stream_lost`.
    pub fn oracle_wasapi_stream_lost() -> c_int;
    /// `monitor->retry_wait`, or 0 without a monitor.
    pub fn oracle_wasapi_retry_wait() -> c_longlong;
    /// `monitor->retry_at`, or 0 without a monitor.
    pub fn oracle_wasapi_retry_at() -> c_longlong;
    /// The monitoring device id the last endpoint open was given, or "".
    pub fn oracle_wasapi_opened_device_id() -> *const c_char;
}

/// `enum oracle_wasapi_probe_scenario` in oracle/wasapi_output_host.h.
pub const PROBE_LOW_LATENCY: c_int = 0;
/// No `IAudioClient3`: `QueryInterface()` returns `E_NOINTERFACE`.
pub const PROBE_NO_CLIENT3: c_int = 1;
/// `GetSharedModeEnginePeriod()` fails.
pub const PROBE_ENGINE_PERIOD_FAILS: c_int = 2;
/// The engine period is 0, so the minimum period is not usable.
pub const PROBE_NO_MIN_PERIOD: c_int = 3;
/// `InitializeSharedAudioStream()` fails at the minimum period.
pub const PROBE_SHARED_STREAM_FAILS: c_int = 4;
/// The legacy `Initialize()` fails too.
pub const PROBE_LEGACY_FAILS: c_int = 5;

unsafe extern "C" {
    /// Runs one `enum oracle_wasapi_probe_scenario` and leaves the probe's
    /// trace, log line and `Initialize()` arguments behind.
    pub fn oracle_wasapi_probe_run(scenario: c_int);
    /// What `audio_monitor_init_wasapi()` returned.
    pub fn oracle_wasapi_probe_initialized() -> c_int;
    /// The last line the probe logged, formatted; `""` when it logged none.
    pub fn oracle_wasapi_probe_log() -> *const c_char;
    /// The frames `InitializeSharedAudioStream()` was given, 0 when it was
    /// never called.
    pub fn oracle_wasapi_probe_shared_period() -> c_uint;
    /// The duration the legacy `Initialize()` was given, 0 when it was never
    /// called.
    pub fn oracle_wasapi_probe_legacy_duration() -> c_longlong;
}

/// `enum oracle_wasapi_playback_scenario` in oracle/wasapi_output_host.h.
pub const PLAYBACK_PLAY: c_int = 0;
/// The source's volume is 0.5, so every sample is scaled.
pub const PLAYBACK_VOLUME: c_int = 1;
/// The volume is within `EPSILON` of 1.0, so it is not applied.
pub const PLAYBACK_VOLUME_WITHIN_EPSILON: c_int = 2;
/// Another thread holds the playback lock.
pub const PLAYBACK_TRY_LOCK_FAILS: c_int = 3;
/// The source has no activate references left.
pub const PLAYBACK_NO_ACTIVATE_REFS: c_int = 4;
/// `audio_resampler_resample()` fails.
pub const PLAYBACK_RESAMPLE_FAILS: c_int = 5;
/// `GetCurrentPadding()` fails.
pub const PLAYBACK_PADDING_FAILS: c_int = 6;
/// `GetBuffer()` fails.
pub const PLAYBACK_GET_BUFFER_FAILS: c_int = 7;
/// `ReleaseBuffer()` fails.
pub const PLAYBACK_RELEASE_BUFFER_FAILS: c_int = 8;
/// The source is decoupled, so its audio is not synced to its video.
pub const PLAYBACK_DECOUPLED: c_int = 9;
/// The queued audio is ahead of the video: it is held back.
pub const PLAYBACK_HOLD: c_int = 10;
/// The queued audio is behind the video: the front packet is cut.
pub const PLAYBACK_DRAG: c_int = 11;
/// The queue is more than a second old: it is emptied.
pub const PLAYBACK_STALE: c_int = 12;
/// The video stood still: the audio plays without being synced to it.
pub const PLAYBACK_STALLED: c_int = 13;
/// `GetBuffer()` fails again, and the loss is logged already.
pub const PLAYBACK_GET_BUFFER_FAILS_AGAIN: c_int = 14;
/// A packet plays after a logged loss.
pub const PLAYBACK_PLAYS_AGAIN: c_int = 15;
/// The device could not be opened, and the wait is not over.
pub const PLAYBACK_WAITS: c_int = 16;
/// The first try to open the device after a loss fails.
pub const PLAYBACK_OPEN_FAILS: c_int = 17;
/// The wait is over, and the next try fails too.
pub const PLAYBACK_OPEN_FAILS_AGAIN: c_int = 18;

/// `enum oracle_wasapi_playback_field` in oracle/wasapi_output_host.h: the
/// monitor the scenario left behind, in order.
pub const PLAYBACK_QUEUE_SIZE: usize = 0;
/// The front packet's timestamp, 0 when the queue is empty.
pub const PLAYBACK_QUEUE_FRONT_TS: usize = 1;
/// `monitor->last_recv_time`.
pub const PLAYBACK_LAST_RECV_TIME: usize = 2;
/// `monitor->prev_video_ts`.
pub const PLAYBACK_PREV_VIDEO_TS: usize = 3;
/// `monitor->time_since_prev`.
pub const PLAYBACK_TIME_SINCE_PREV: usize = 4;
/// `monitor->client != NULL`.
pub const PLAYBACK_HAS_CLIENT: usize = 5;
/// `monitor->render != NULL`.
pub const PLAYBACK_HAS_RENDER: usize = 6;
/// `monitor->resampler != NULL`.
pub const PLAYBACK_HAS_RESAMPLER: usize = 7;
/// `monitor->buf.num`: the scratch buffer's element count, which
/// `pop_packet()` resizes to a byte count for `DARRAY(uint8_t)`.
pub const PLAYBACK_BUF_SIZE: usize = 8;
/// The frames `ReleaseBuffer()` was given, 0 when it was never called.
pub const PLAYBACK_OUTPUT_FRAMES: usize = 9;
/// The sum of the floats the device was given, 0 when nothing was written.
pub const PLAYBACK_OUTPUT_CHECKSUM: usize = 10;
/// `monitor->stream_lost`.
pub const PLAYBACK_STREAM_LOST: usize = 11;
/// `monitor->retry_wait`.
pub const PLAYBACK_RETRY_WAIT: usize = 12;
/// `monitor->retry_at`.
pub const PLAYBACK_RETRY_AT: usize = 13;

unsafe extern "C" {
    /// Runs one `enum oracle_wasapi_playback_scenario` from a clean host and
    /// leaves the trace and the monitor's fields behind.
    pub fn oracle_wasapi_playback_run(scenario: c_int);
    /// One field of `enum oracle_wasapi_playback_field`, or -1 past the end.
    pub fn oracle_wasapi_playback_field(which: usize) -> c_longlong;
}

/// `CREATE_RETRIES_ON_DEVICE_CHANGE`: the device changes at `GetDevice()`.
pub const CREATE_RETRIES_ON_DEVICE_CHANGE: c_int = 5;
/// `RESET_RETRIES_ON_DEVICE_CHANGE`: the device changes during reset.
pub const RESET_RETRIES_ON_DEVICE_CHANGE: c_int = 6;
/// `CREATE_OPEN_FAILS_THEN_DEVICE_CHANGES`: first open fails while the
/// device changes, and the retry opens the new one.
pub const CREATE_OPEN_FAILS_THEN_DEVICE_CHANGES: c_int = 7;
