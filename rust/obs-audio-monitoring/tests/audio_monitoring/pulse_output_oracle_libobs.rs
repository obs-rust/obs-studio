//! The Rust PulseAudio output monitor on the Tier 3 oracle's fake libobs
//! (`oracle/pulse_output_adapter_posix.c`), the one the reference C runs on:
//! the same monitor list, sources, clock, task queue and capture callback.

use std::ffi::{c_char, c_int, c_long, c_void};

use obs_audio_monitoring::ffi::pulse_output::{
    self as port, CaptureCallback, Libobs, SinkEvents, Task,
};
use obs_audio_monitoring::pulse_output::MAX_AV_PLANES;
use obs_media_io::ffi::audio_io::{audio_output_info, resample_info};

unsafe extern "C" {
    fn oracle_pulse_output_blog(level: c_int, format: *const c_char, ...);
    fn pulse_out_copy_monitoring_device_id() -> *mut c_char;
    fn pulse_out_free_string(string: *mut c_char);
    fn pulse_out_device_id_is_current(id: *const c_char) -> bool;
    fn pulse_out_monitors_lock();
    fn pulse_out_monitors_unlock();
    fn pulse_out_monitor_count() -> usize;
    fn pulse_out_monitor_at(index: usize) -> *mut c_void;
    fn pulse_out_register_monitor_if_current(monitor: *mut c_void, id: *const c_char) -> bool;
    fn pulse_out_unregister_monitor(monitor: *mut c_void);
    fn pulse_out_source_output_flags(source: *const c_void) -> u32;
    fn pulse_out_activate_refs(source: *mut c_void) -> c_long;
    fn pulse_out_user_volume(source: *const c_void) -> f32;
    fn pulse_out_source_settings(source: *mut c_void) -> *mut c_void;
    fn pulse_out_settings_device_id(settings: *mut c_void) -> *const c_char;
    fn pulse_out_release_settings(settings: *mut c_void);
    fn pulse_out_source_get_ref(source: *mut c_void) -> *mut c_void;
    fn pulse_out_source_release(source: *mut c_void);

    fn oracle_pulse_output_obs_source_get_name(source: *const c_void) -> *const c_char;
    fn oracle_pulse_output_obs_source_add_audio_capture_callback(
        source: *mut c_void,
        callback: CaptureCallback,
        param: *mut c_void,
    );
    fn oracle_pulse_output_obs_source_remove_audio_capture_callback(
        source: *mut c_void,
        callback: CaptureCallback,
        param: *mut c_void,
    );
    fn oracle_pulse_output_obs_reset_audio_monitoring();
    fn oracle_pulse_output_audio_output_get_info(audio: *const c_void) -> *const audio_output_info;
    fn oracle_pulse_output_audio_resampler_create(
        to: *const resample_info,
        from: *const resample_info,
    ) -> *mut c_void;
    fn oracle_pulse_output_audio_resampler_destroy(resampler: *mut c_void);
    fn oracle_pulse_output_audio_resampler_resample(
        resampler: *mut c_void,
        output: *mut *mut u8,
        frames: *mut u32,
        ts_offset: *mut u64,
        input: *const *const u8,
        in_frames: u32,
    ) -> bool;
    fn oracle_pulse_output_os_gettime_ns() -> u64;
    fn oracle_pulse_output_os_sleep_ms(ms: u32);
    fn oracle_pulse_output_os_task_queue_create() -> *mut c_void;
    fn oracle_pulse_output_os_task_queue_destroy(queue: *mut c_void);
    fn oracle_pulse_output_os_task_queue_inside(queue: *mut c_void) -> bool;
    fn oracle_pulse_output_os_task_queue_queue_task(
        queue: *mut c_void,
        task: Task,
        param: *mut c_void,
    ) -> bool;
}

static SINK_EVENTS: SinkEvents = SinkEvents::new();

pub struct Oracle;

/// The Rust monitor's host on the oracle's libobs.
pub type OracleHost = port::Adapter<Oracle>;

// SAFETY: every method is the oracle's fake of the libobs call it names. One
// scenario runs at a time, and its fixture outlives the monitor.
unsafe impl Libobs for Oracle {
    fn sink_events() -> &'static SinkEvents {
        &SINK_EVENTS
    }
    const BLOG: unsafe extern "C" fn(level: c_int, format: *const c_char, ...) =
        oracle_pulse_output_blog;

    fn copy_monitoring_device_id() -> *mut c_char {
        // SAFETY: see the impl.
        unsafe { pulse_out_copy_monitoring_device_id() }
    }
    fn free_monitoring_device_id(id: *mut c_char) {
        // SAFETY: see the impl.
        unsafe { pulse_out_free_string(id) }
    }
    fn device_id_is_current(id: *const c_char) -> bool {
        // SAFETY: see the impl.
        unsafe { pulse_out_device_id_is_current(id) }
    }
    fn audio_output_info() -> *const audio_output_info {
        // SAFETY: see the impl.
        unsafe { oracle_pulse_output_audio_output_get_info(std::ptr::null()) }
    }
    fn reset_audio_monitoring() {
        // SAFETY: see the impl.
        unsafe { oracle_pulse_output_obs_reset_audio_monitoring() }
    }
    fn monitors_lock() {
        // SAFETY: see the impl.
        unsafe { pulse_out_monitors_lock() }
    }
    fn monitors_unlock() {
        // SAFETY: see the impl.
        unsafe { pulse_out_monitors_unlock() }
    }
    fn monitor_count() -> usize {
        // SAFETY: see the impl.
        unsafe { pulse_out_monitor_count() }
    }
    fn monitor_at(index: usize) -> *mut c_void {
        // SAFETY: see the impl.
        unsafe { pulse_out_monitor_at(index) }
    }
    fn register_monitor_if_current(monitor: *mut c_void, id: *const c_char) -> bool {
        // SAFETY: see the impl.
        unsafe { pulse_out_register_monitor_if_current(monitor, id) }
    }
    fn unregister_monitor(monitor: *mut c_void) {
        // SAFETY: see the impl.
        unsafe { pulse_out_unregister_monitor(monitor) }
    }

    fn source_name(source: *mut c_void) -> *const c_char {
        // SAFETY: see the impl.
        unsafe { oracle_pulse_output_obs_source_get_name(source) }
    }
    fn source_output_flags(source: *mut c_void) -> u32 {
        // SAFETY: see the impl.
        unsafe { pulse_out_source_output_flags(source) }
    }
    fn source_activate_refs(source: *mut c_void) -> i64 {
        // `long` is already `i64` on the 64-bit hosts.
        #[allow(clippy::useless_conversion)]
        // SAFETY: see the impl.
        let refs = i64::from(unsafe { pulse_out_activate_refs(source) });
        refs
    }
    fn source_user_volume(source: *mut c_void) -> f32 {
        // SAFETY: see the impl.
        unsafe { pulse_out_user_volume(source) }
    }
    fn source_settings(source: *mut c_void) -> *mut c_void {
        // SAFETY: see the impl.
        unsafe { pulse_out_source_settings(source) }
    }
    fn settings_device_id(settings: *mut c_void) -> *const c_char {
        // SAFETY: see the impl.
        unsafe { pulse_out_settings_device_id(settings) }
    }
    fn release_settings(settings: *mut c_void) {
        // SAFETY: see the impl.
        unsafe { pulse_out_release_settings(settings) }
    }
    fn source_get_ref(source: *mut c_void) -> *mut c_void {
        // SAFETY: see the impl.
        unsafe { pulse_out_source_get_ref(source) }
    }
    fn source_release(source: *mut c_void) {
        // SAFETY: see the impl.
        unsafe { pulse_out_source_release(source) }
    }
    fn add_capture_callback(source: *mut c_void, callback: CaptureCallback, param: *mut c_void) {
        // SAFETY: see the impl.
        unsafe {
            oracle_pulse_output_obs_source_add_audio_capture_callback(source, callback, param)
        }
    }
    fn remove_capture_callback(source: *mut c_void, callback: CaptureCallback, param: *mut c_void) {
        // SAFETY: see the impl.
        unsafe {
            oracle_pulse_output_obs_source_remove_audio_capture_callback(source, callback, param)
        }
    }

    fn resampler_create(to: &resample_info, from: &resample_info) -> *mut c_void {
        // SAFETY: see the impl.
        unsafe { oracle_pulse_output_audio_resampler_create(to, from) }
    }
    fn resampler_destroy(resampler: *mut c_void) {
        // SAFETY: see the impl.
        unsafe { oracle_pulse_output_audio_resampler_destroy(resampler) }
    }
    fn resample(
        resampler: *mut c_void,
        output: &mut [*mut u8; MAX_AV_PLANES],
        frames: &mut u32,
        input: &[*const u8; MAX_AV_PLANES],
        in_frames: u32,
    ) -> bool {
        let mut ts_offset = 0;
        // SAFETY: see the impl.
        unsafe {
            oracle_pulse_output_audio_resampler_resample(
                resampler,
                output.as_mut_ptr(),
                frames,
                &mut ts_offset,
                input.as_ptr(),
                in_frames,
            )
        }
    }

    fn now_ns() -> u64 {
        // SAFETY: see the impl.
        unsafe { oracle_pulse_output_os_gettime_ns() }
    }
    fn sleep_ms(ms: u32) {
        // SAFETY: see the impl.
        unsafe { oracle_pulse_output_os_sleep_ms(ms) }
    }
    fn queue_create() -> *mut c_void {
        // SAFETY: see the impl.
        unsafe { oracle_pulse_output_os_task_queue_create() }
    }
    fn queue_destroy(queue: *mut c_void) {
        // SAFETY: see the impl.
        unsafe { oracle_pulse_output_os_task_queue_destroy(queue) }
    }
    fn queue_task(queue: *mut c_void, task: Task, param: *mut c_void) {
        // SAFETY: see the impl.
        assert!(unsafe { oracle_pulse_output_os_task_queue_queue_task(queue, task, param) });
    }
    fn queue_inside(queue: *mut c_void) -> bool {
        // SAFETY: see the impl.
        unsafe { oracle_pulse_output_os_task_queue_inside(queue) }
    }
}

/// `audio_monitor_create()` on the oracle's libobs.
///
/// # Safety
///
/// `source` is the live fixture source.
pub unsafe extern "C" fn audio_monitor_create(source: *mut c_void) -> *mut c_void {
    // SAFETY: the caller's contract.
    unsafe { port::create::<Oracle>(source) }
}

/// `audio_monitor_reset()` on the oracle's libobs.
///
/// # Safety
///
/// `monitor` came from [`audio_monitor_create`].
pub unsafe extern "C" fn audio_monitor_reset(monitor: *mut c_void) {
    // SAFETY: the caller's contract.
    unsafe { port::reset::<Oracle>(monitor) }
}

/// `audio_monitor_reset_finish()` on the oracle's libobs.
///
/// # Safety
///
/// The fixture is live.
pub unsafe extern "C" fn audio_monitor_reset_finish() {
    // SAFETY: the caller's contract.
    unsafe { port::reset_finish::<Oracle>() }
}

/// `audio_monitor_destroy()` on the oracle's libobs.
///
/// # Safety
///
/// `monitor` came from [`audio_monitor_create`] and is not used again.
pub unsafe extern "C" fn audio_monitor_destroy(monitor: *mut c_void) {
    // SAFETY: the caller's contract.
    unsafe { port::destroy::<Oracle>(monitor) }
}
