//! Safe core of `libobs/obs-audio-init.c.h`: `obs_init_audio()`,
//! `stop_audio()` and `obs_free_audio()` (#6528).
//!
//! - [`init_audio`]: the two mutexes (the first destroyed again when the
//!   second fails), the flag that lets [`free_audio`] destroy them (#2910),
//!   the first audio task, the monitoring device's default name and id, no
//!   duplicated source, the monitoring mix when the host enables it, the
//!   `deduplication_changed` signal, and the audio output.
//! - [`stop_audio`]: the audio output closed and cleared, when there is one.
//! - [`free_audio`]: the output closed, the core's audio lists, strings,
//!   monitoring mix and tasks freed, the mutexes destroyed only when
//!   [`init_audio`] made them, and the audio state zeroed.
//!
//! [`Host`] is the seam: every method is one step of the original, in the
//! order the original took it.

#![deny(
    clippy::arithmetic_side_effects,
    clippy::as_conversions,
    clippy::indexing_slicing,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::todo,
    clippy::unimplemented,
    clippy::unreachable
)]

use core::ffi::CStr;

/// `AUDIO_OUTPUT_SUCCESS` (`media-io/audio-io.h`).
pub const OUTPUT_SUCCESS: i32 = 0;
/// `AUDIO_OUTPUT_INVALIDPARAM`.
pub const OUTPUT_INVALIDPARAM: i32 = -1;

/// The monitoring device's name until one is set.
pub const DEFAULT_DEVICE_NAME: &CStr = c"Default";
/// The monitoring device's id until one is set.
pub const DEFAULT_DEVICE_ID: &CStr = c"default";

/// The original's `LOG_ERROR` lines.
pub const MIX_FAILED: &CStr = c"Failed to create audio monitoring mix";
pub const INVALID_PARAMETERS: &CStr = c"Invalid audio parameters specified";
pub const OPEN_FAILED: &CStr = c"Could not open audio output";

/// The core whose audio is opened, stopped and freed: one method per step of
/// the original.
pub trait Host {
    /// `pthread_mutex_init_value()` then `pthread_mutex_init_recursive()` on
    /// `monitoring_mutex`; true when it succeeded.
    fn init_monitoring_mutex(&mut self) -> bool;
    /// `pthread_mutex_init(&task_mutex, NULL) == 0`.
    fn init_task_mutex(&mut self) -> bool;
    fn destroy_monitoring_mutex(&mut self);
    fn destroy_task_mutex(&mut self);
    /// `mutexes_initialised = true`.
    fn set_mutexes_initialised(&mut self);
    fn mutexes_initialised(&mut self) -> bool;
    /// The `set_audio_thread` task pushed onto the audio task queue.
    fn queue_audio_thread(&mut self);
    /// `bstrdup()` copies of `name` and `id` as the monitoring device.
    fn set_monitoring_device(&mut self, name: &CStr, id: &CStr);
    /// `monitoring_duplicating_source = NULL`.
    fn clear_duplicating_source(&mut self);
    /// `obs_host_monitoring_mix_enabled()`.
    fn monitoring_mix_enabled(&mut self) -> bool;
    /// `monitoring_mix_create()` at the info's rate and channel count, stored;
    /// true when it was created.
    fn create_monitoring_mix(&mut self) -> bool;
    /// `signal_handler_add()` and `signal_handler_connect()` of
    /// `deduplication_changed`.
    fn connect_deduplication(&mut self);
    /// `audio_output_open(&audio->audio, ai)`'s code.
    fn open_output(&mut self) -> i32;
    /// `blog(LOG_ERROR, message)`.
    fn log_error(&mut self, message: &CStr);

    /// `audio->audio != NULL`.
    fn has_output(&mut self) -> bool;
    /// `audio_output_close(audio->audio)`.
    fn close_output(&mut self);
    /// `audio->audio = NULL`.
    fn clear_output(&mut self);
    /// `buffered_timestamps`, `render_order` and `root_nodes` freed.
    fn free_render_lists(&mut self);
    /// `monitors` and the monitoring device's name and id freed.
    fn free_monitoring(&mut self);
    /// `monitoring_mix_destroy()`, then `monitoring_mix = NULL`.
    fn destroy_monitoring_mix(&mut self);
    /// The task queue freed.
    fn free_tasks(&mut self);
    /// The whole audio state zeroed.
    fn clear(&mut self);
}

/// `obs_init_audio()`: true once the audio output is open.
pub fn init_audio<H: Host>(host: &mut H) -> bool {
    if !host.init_monitoring_mutex() {
        return false;
    }
    if !host.init_task_mutex() {
        host.destroy_monitoring_mutex();
        return false;
    }
    // Both are live now; free_audio() may only destroy them from here on.
    host.set_mutexes_initialised();

    host.queue_audio_thread();

    host.set_monitoring_device(DEFAULT_DEVICE_NAME, DEFAULT_DEVICE_ID);
    host.clear_duplicating_source();
    if host.monitoring_mix_enabled() && !host.create_monitoring_mix() {
        host.log_error(MIX_FAILED);
    }

    host.connect_deduplication();

    match host.open_output() {
        OUTPUT_SUCCESS => true,
        OUTPUT_INVALIDPARAM => {
            host.log_error(INVALID_PARAMETERS);
            false
        }
        _ => {
            host.log_error(OPEN_FAILED);
            false
        }
    }
}

/// `stop_audio()`: the output closed and cleared, when there is one.
pub fn stop_audio<H: Host>(host: &mut H) {
    if host.has_output() {
        host.close_output();
        host.clear_output();
    }
}

/// `obs_free_audio()`: everything the audio state owns released, then the
/// state zeroed.
pub fn free_audio<H: Host>(host: &mut H) {
    if host.has_output() {
        host.close_output();
    }

    host.free_render_lists();
    host.free_monitoring();
    host.destroy_monitoring_mix();
    host.free_tasks();
    // Only the mutexes init_audio() created; this also runs for a core that
    // was never opened (obs_reset_audio2(NULL), #2910).
    if host.mutexes_initialised() {
        host.destroy_task_mutex();
        host.destroy_monitoring_mutex();
    }

    host.clear();
}
