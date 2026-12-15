//! `oracle_*` build of `libobs/audio-monitoring/win32/wasapi-output.c.h`
//! (#6800): the lifecycle half and the IAudioClient3 probe its
//! `audio_monitor_init_wasapi()` runs inline, over the fake COM host of
//! oracle/wasapi_output_windows.c: the unmodified C compiled with its three
//! exported functions renamed, so it can link next to the Rust shims.
//!
//! The lifecycle driver runs one scenario and leaves the trace of the calls it
//! made and the fields of the monitor it built behind for the parity test; the
//! probe driver runs one `audio_monitor_init_wasapi()` and leaves the probe's
//! own trace, its log line and its two `Initialize()` arguments.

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
