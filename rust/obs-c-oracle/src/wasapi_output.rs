//! `oracle_*` build of `libobs/audio-monitoring/win32/wasapi-output.c.h`
//! (#6800, the lifecycle half), over the fake COM host of
//! oracle/wasapi_output_windows.c: the unmodified C compiled with its three
//! exported functions renamed, so it can link next to the Rust shims.
//!
//! The driver runs one scenario and leaves the trace of the calls it made and
//! the fields of the monitor it built behind for the parity test.

use core::ffi::{c_char, c_int};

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
