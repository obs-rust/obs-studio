//! `oracle_*` build of
//! `libobs/audio-monitoring/osx/coreaudio-output.c.h` (#7071): the CoreAudio
//! audio monitor's HAL IOProc path and its legacy AudioQueue path over the
//! fake CoreAudio, AudioQueue and CoreFoundation objects of
//! `oracle/coreaudio_output.c`: the unmodified C compiled with its entry
//! points renamed, so it can link next to the Rust shims. The adapter the
//! hybrid keeps is compiled from `oracle/coreaudio_output_adapter.c`, so its
//! Apple and libobs calls run against the same fakes and land in the same
//! trace.
//!
//! One driver, `oracle_coreaudio_out_run()`, runs one scenario from a clean
//! host and leaves the trace of the calls it made, the logs it printed and
//! the monitor state it reached behind for the parity test, which runs the
//! same scenario through the Rust core.

use core::ffi::{c_char, c_int};

unsafe extern "C" {
    /// Runs one `oracle_coreaudio_out_scenario` from a clean host and leaves
    /// the trace, the logs and the monitor state behind.
    pub fn oracle_coreaudio_out_run(scenario: c_int);
    /// How many calls the scenario made.
    pub fn oracle_coreaudio_out_trace_len() -> usize;
    /// The `index`th call; a NUL-terminated name.
    pub fn oracle_coreaudio_out_trace_at(index: usize) -> *const c_char;
    /// How many lines the scenario logged.
    pub fn oracle_coreaudio_out_log_count() -> usize;
    /// The `index`th log line; a NUL-terminated string.
    pub fn oracle_coreaudio_out_log_at(index: usize) -> *const c_char;
    /// Whether `audio_monitor_create()` returned a monitor.
    pub fn oracle_coreaudio_out_created() -> c_int;
    /// The monitor's `channels`.
    pub fn oracle_coreaudio_out_channels() -> u32;
    /// The monitor's `use_hal`.
    pub fn oracle_coreaudio_out_use_hal() -> c_int;
    /// The monitor's `hal_device_id`.
    pub fn oracle_coreaudio_out_hal_device_id() -> u32;
    /// The monitor's `hal_device_channels`.
    pub fn oracle_coreaudio_out_hal_device_channels() -> u32;
    /// How many of the `MAX_AUDIO_CHANNELS` HAL rings exist.
    pub fn oracle_coreaudio_out_ring_count() -> c_int;
    /// Whether the monitor's `hal_io_proc_id` is set.
    pub fn oracle_coreaudio_out_io_proc() -> c_int;
    /// Whether the monitor's `queue` is set.
    pub fn oracle_coreaudio_out_queue() -> c_int;
    /// How many of the three AudioQueue buffers exist.
    pub fn oracle_coreaudio_out_buffer_count() -> c_int;
    /// Whether the monitor's `resampler` is set.
    pub fn oracle_coreaudio_out_resampler() -> c_int;
    /// The `to.speakers` configured on the monitor's active resampler (or 0).
    pub fn oracle_coreaudio_out_resampler_to_speakers() -> i32;
    /// The `from.speakers` configured on the monitor's active resampler (or 0).
    pub fn oracle_coreaudio_out_resampler_from_speakers() -> i32;
    /// The free-buffer deque's size in bytes.
    pub fn oracle_coreaudio_out_empty_buffers() -> usize;
    /// The queued-audio deque's size in bytes.
    pub fn oracle_coreaudio_out_new_data() -> usize;
    /// The monitor's `buffer_size` in bytes.
    pub fn oracle_coreaudio_out_buffer_size() -> usize;
    /// The monitor's `wait_size` in bytes.
    pub fn oracle_coreaudio_out_wait_size() -> usize;
    /// The monitor's `active`.
    pub fn oracle_coreaudio_out_active() -> c_int;
    /// The monitor's `paused`.
    pub fn oracle_coreaudio_out_paused() -> c_int;
    /// The monitor's `ignore`.
    pub fn oracle_coreaudio_out_ignored() -> c_int;
    /// How many capture callbacks the scenario delivered (negative when it
    /// removed more than it added).
    pub fn oracle_coreaudio_out_callbacks() -> c_int;
    /// `obs->audio.monitors`' item count.
    pub fn oracle_coreaudio_out_registered() -> usize;
}

// Lifecycle scenarios.
pub const CREATE_HAL_AND_DESTROY: i32 = 0;
pub const CREATE_QUEUE_AND_DESTROY: i32 = 1;
pub const SELF_MONITOR_IGNORED: i32 = 2;
pub const NO_DEVICE_ID: i32 = 3;

// HAL init failure scenarios.
pub const HAL_IO_PROC_FAILS: i32 = 4;
pub const HAL_DEVICE_START_FAILS: i32 = 5;
pub const HAL_RING_CREATE_FAILS: i32 = 6;

// AudioQueue init failure scenarios.
pub const QUEUE_NEW_FAILS: i32 = 7;
pub const QUEUE_SET_DEVICE_FAILS: i32 = 8;
pub const QUEUE_SET_VOLUME_FAILS: i32 = 9;
pub const QUEUE_ALLOCATE_FAILS: i32 = 10;
pub const QUEUE_RESAMPLER_FAILS: i32 = 11;
pub const QUEUE_START_FAILS: i32 = 12;

// Lifecycle reset.
pub const RESET_HAL: i32 = 13;

// Playback scenarios.
pub const HAL_PLAYBACK: i32 = 14;
pub const HAL_PAUSE: i32 = 15;
pub const QUEUE_PLAYBACK_AND_BUFFERS: i32 = 16;

// The one scenario the parity set leaves out on purpose: the C's
// `coreaudio_monitor_recover_failed_enqueue()` answers false and the Rust
// pacing's answers true (coreaudio_pacing::recover_failed_enqueue), so the
// failed enqueue's buffer and the fill loop after it differ by design.
pub const QUEUE_ENQUEUE_FAILS: i32 = 17;

// HAL device channel-layout mapping & AudioQueue fallback scenarios (#8114).
pub const HAL_MONO_FROM_STEREO_MIX: i32 = 18;
pub const HAL_UNSUPPORTED_7CH_FALLS_BACK: i32 = 19;
pub const HAL_MONO_IO_PROC_FAILS_FALLBACK: i32 = 20;

// Monitoring device selection changes while a monitor is being opened (#8045).
pub const CREATE_RETRIES_ON_DEVICE_CHANGE: i32 = 21;
pub const RESET_EXHAUSTS_ON_DEVICE_CHANGE: i32 = 22;
