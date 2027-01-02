//! Test-only bindings for the PulseAudio output monitor oracle
//! (`oracle/pulse_output_posix.c`) and its fake host
//! (`oracle/pulse_output_adapter_posix.c`, `oracle/pulse_output_host.h`).
//!
//! The reference C and the Rust port's adapter share the adapter translation
//! unit and the fake libpulse server of [`crate::pulse_wrapper`], so a Tier 3
//! test runs one side, takes the fake server's trace, resets, and runs the
//! other side from the same fixture.

use core::ffi::{c_char, c_int, c_long, c_void};

unsafe extern "C" {
    /// `audio_monitor_create()`, renamed by `oracle/pulse_output_posix.c`.
    pub fn oracle_audio_monitor_create(source: *mut c_void) -> *mut c_void;
    /// `audio_monitor_reset()`, renamed by `oracle/pulse_output_posix.c`.
    pub fn oracle_audio_monitor_reset(monitor: *mut c_void);
    /// `audio_monitor_reset_finish()`, renamed by `oracle/pulse_output_posix.c`.
    pub fn oracle_audio_monitor_reset_finish();
    /// `audio_monitor_destroy()`, renamed by `oracle/pulse_output_posix.c`.
    pub fn oracle_audio_monitor_destroy(monitor: *mut c_void);

    /// The fake libobs core, its monitor list and the monitoring device.
    pub fn oracle_pulse_output_host_reset();
    /// A zeroed `obs_source_t` with `output_flags`, a name and a `device_id`
    /// setting. Free it with [`oracle_pulse_output_source_free`].
    pub fn oracle_pulse_output_source_new(
        output_flags: u32,
        name: *const c_char,
        device_id: *const c_char,
    ) -> *mut c_void;
    pub fn oracle_pulse_output_source_free(source: *mut c_void);
    /// Sets `obs->audio.monitoring_device_id`.
    pub fn oracle_pulse_output_set_monitoring_device(id: *const c_char);

    /// The adapter's queue and server-lost backoff, back to their initial
    /// values.
    pub fn oracle_pulse_output_adapter_reset();
    /// Runs the fake task queue to empty, in order.
    pub fn oracle_pulse_output_run_queue();

    /// Sets the time `os_gettime_ns()` reports; the host reset puts it to 0.
    pub fn oracle_pulse_output_set_time(now_ns: u64);
    /// Sets the source's volume and activation count; a new one has 1 and 1.
    pub fn oracle_pulse_output_source_set(source: *mut c_void, volume: f32, activate_refs: c_long);
    /// Hands `frames` frames of a fixed sweep to the capture callback the monitor
    /// added last, and returns whether there was one.
    pub fn oracle_pulse_output_fire_audio(source: *mut c_void, frames: u32) -> bool;

    /// Invokes the sink subscription callback the fake libpulse stored.
    pub fn oracle_pulse_shim_fire_sink_event(event: c_int, index: u32);

    /// Moves the stream to `state` and invokes the state callback the fake
    /// libpulse stored for it. Returns whether there was one.
    pub fn oracle_pulse_shim_fire_stream_state(state: c_int) -> bool;

    /// What the fake server says about the stream's buffer; `corrupt` is 1 for
    /// the write index, 2 for the read index, 3 for both.
    pub fn oracle_pulse_shim_set_timing(
        write_index: i64,
        read_index: i64,
        playing: c_int,
        corrupt: c_int,
        tlength: u32,
    );
    /// The most bytes one write to the fake server may have; 0 refuses it.
    pub fn oracle_pulse_shim_set_write_limit(bytes: usize);

    /// The lines logged so far, as `level | format | text`; resets them.
    pub fn oracle_pulse_output_take_log(out: *mut c_char, capacity: usize) -> usize;

    // The original C's log lines, in the adapter.
    pub fn pulse_out_log_server(name: *const c_char, version: *const c_char);
    pub fn pulse_out_log_sink_format(format: *const c_char, rate: u32, channels: u8);
    pub fn pulse_out_log_format_unsupported(from: *const c_char, to: *const c_char);
    pub fn pulse_out_log_channels_unsupported(from: u8, to: u8);
    pub fn pulse_out_log_dropped(device: *const c_char, behind_ms: u64, dropped_ms: u64);
    pub fn pulse_out_log_stopped(device: *const c_char);
    pub fn pulse_out_log_counts(packets: u64, frames: u64);
    pub fn pulse_out_log_feedback(device_id: *const c_char);
    pub fn pulse_out_log_no_server_info();
    pub fn pulse_out_log_no_sink_info();
    pub fn pulse_out_log_fallback(device: *const c_char);
    pub fn pulse_out_log_invalid_source_info();
    pub fn pulse_out_log_invalid_spec();
    pub fn pulse_out_log_resampler_failed(func: *const c_char);
    pub fn pulse_out_log_no_stream();
    pub fn pulse_out_log_no_connect();
    pub fn pulse_out_log_started(device: *const c_char, fallback: bool);
    pub fn pulse_out_log_server_lost();
    pub fn pulse_out_log_stream_lost(device: *const c_char);
}

/// The lines both sides logged since the last take or host reset, each with
/// its level and the format a log handler gets. `PRIu8` is `%u` or `%hhu`,
/// as the C library's headers have it; both read `%u` here.
pub fn take_log() -> Vec<String> {
    let mut buffer = vec![0u8; 65536];
    // SAFETY: a writable buffer of the capacity passed.
    let len = unsafe { oracle_pulse_output_take_log(buffer.as_mut_ptr().cast(), buffer.len()) };
    String::from_utf8_lossy(buffer.get(..len).unwrap_or_default())
        .lines()
        .map(|line| line.replace("%hhu", "%u"))
        .collect()
}
