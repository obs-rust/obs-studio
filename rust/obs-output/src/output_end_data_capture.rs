//! `obs_output_end_data_capture()` and its body
//! `obs_output_end_data_capture_internal()`
//! (`libobs/obs-output-end-data-capture.c.h`, #6248).
//!
//! A NULL output stops at the `obs_output_valid()` diagnostic. Otherwise
//! `starting` is cleared, and:
//!
//! - An output that is not active, or whose data is not active, ends at
//!   once. Asked to signal, it copies the stop parameters (the stop code and
//!   the last error), then, when it is not active, encoded
//!   ([`output_stop::encoded`]) and no end-capture thread runs, joins the
//!   finished one and starts the thread that shuts its unstarted encoders
//!   down (marked joinable unless [`output_stop::thread_failed`]); then it
//!   sends "stop", resets the stop code to success and sets the stopping
//!   event. Not asked to signal, it does nothing more.
//! - With an active delay, `delay_capturing` is cleared; with no restart
//!   references ([`output_stop::end_delay`]) the delay ends with the
//!   capture, otherwise the stopping event is set and it returns.
//! - Otherwise the data is no longer active, a video output
//!   ([`output_stop::has_video`]) logs its frame counts, the previous
//!   end-capture thread is joined, the stop parameters are copied when
//!   asked to signal, and the end-capture thread starts (inline after a
//!   warning when it cannot); then "stop" is sent with the copied
//!   parameters and the stop code reset.
//!
//! Every read and write of the output goes through [`Output`], in the
//! original's order, so the private layout, the atomics, the threads, the
//! joins, the frame log, the stop parameters and the signals stay in C.
use core::ffi::CStr;

/// `obs_output_end_data_capture`: the name its NULL check logs.
pub const END_DATA_CAPTURE: &CStr = c"obs_output_end_data_capture";

/// One output, as `obs_output_end_data_capture_internal()` sees it.
pub trait Output {
    /// The stop parameters `stop_params_init()` copies.
    type Params;
    /// `obs_output_valid(output, func)`: false, after its debug log, for a
    /// NULL output.
    fn valid(&mut self, func: &'static CStr) -> bool;
    /// `os_atomic_set_bool(&output->starting, false)`.
    fn clear_starting(&mut self);
    /// `active(output)`: the loaded `active` atomic.
    fn active(&mut self) -> bool;
    /// `data_active(output)`: the loaded `data_active` atomic.
    fn data_active(&mut self) -> bool;
    /// `output->info.flags`.
    fn flags(&mut self) -> u32;
    /// `data_capture_ending(output)`: the loaded
    /// `end_data_capture_thread_active` atomic.
    fn data_capture_ending(&mut self) -> bool;
    /// `stop_params_init(output, &params)`: the stop code, the last error
    /// and the output, copied.
    fn stop_params(&mut self) -> Self::Params;
    /// `join_end_data_capture_thread(output)`.
    fn join_end_thread(&mut self);
    /// `os_atomic_set_bool(&output->end_data_capture_thread_active, value)`.
    fn set_end_thread_active(&mut self, value: bool);
    /// `pthread_create()` of `shutdown_unstarted_encoders_thread`.
    fn create_shutdown_thread(&mut self) -> i32;
    /// `os_atomic_set_bool(&output->end_data_capture_thread_joinable, true)`.
    fn set_end_thread_joinable(&mut self);
    /// `signal_stop_params(output, &params)`: "stop" with the copied
    /// parameters, which are then freed.
    fn signal_stop(&mut self, params: Self::Params);
    /// `output->stop_code = OBS_OUTPUT_SUCCESS`.
    fn reset_stop_code(&mut self);
    /// `os_event_signal(output->stopping_event)`.
    fn signal_stopping(&mut self);
    /// `delay_active(output)`: the loaded `delay_active` atomic.
    fn delay_active(&mut self) -> bool;
    /// `os_atomic_set_bool(&output->delay_capturing, false)`.
    fn clear_delay_capturing(&mut self);
    /// `os_atomic_load_long(&output->delay_restart_refs)`.
    fn delay_restart_refs(&mut self) -> i64;
    /// `os_atomic_set_bool(&output->delay_active, false)`.
    fn clear_delay_active(&mut self);
    /// `os_atomic_set_bool(&output->data_active, false)`.
    fn clear_data_active(&mut self);
    /// `log_frame_info(output)`.
    fn log_frame_info(&mut self);
    /// `pthread_create()` of `end_data_capture_thread`.
    fn create_end_thread(&mut self) -> i32;
    /// The "Failed to create end_data_capture_thread" warning.
    fn warn_end_thread_failed(&mut self);
    /// `end_data_capture_thread(output)`, inline.
    fn run_end_thread(&mut self);
}

/// `obs_output_end_data_capture_internal(output, signal)`.
pub fn end_data_capture<O: Output>(output: &mut O, signal: bool) {
    let _ = (output, signal);
    todo!("obs_output_end_data_capture_internal (#6248)")
}
