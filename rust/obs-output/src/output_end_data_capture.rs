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
//!   sends "stop" and sets the stopping event. Not asked to signal, it does
//!   nothing more.
//! - With an active delay, `delay_capturing` is cleared; with no restart
//!   references ([`output_stop::end_delay`]) the delay ends with the
//!   capture, otherwise the stopping event is set and it returns.
//! - Otherwise the data is no longer active, a video output
//!   ([`output_stop::has_video`]) logs its frame counts, the previous
//!   end-capture thread is joined, the stop parameters are copied when
//!   asked to signal, and the end-capture thread starts (inline after a
//!   warning when it cannot); then "stop" is sent with the copied
//!   parameters.
//!
//! Intentional difference from the C (#7086): on both paths the stop code is
//! reset to success right after the parameters copy it, before a thread
//! starts or "stop" is sent. The C resets it last, but the end thread sets
//! the stopping event that a new start waits on, and a "stop" handler can
//! start the output again: that start clears the code and can fail with its
//! own, which the late reset overwrote (a TSan race in
//! `test_encoder_error_stop`). "stop" reports the copied code either way.
//!
//! Intentional difference from the C (#7903): of the callers that end the same
//! capture at the same time, one starts the thread. In the C each could start
//! one; a later handle replaced the first, whose thread was never joined. The
//! step that clears `data_active` tells who ended a running capture, and
//! [`Output::claim_shutdown`] who starts the shutdown thread of an inactive
//! output. The others start nothing, send their "stop" and return, as a later
//! caller does in the C. None of them waits for another.
//!
//! Intentional difference from the C (#7927): after libobs answered the stop of
//! an output that waited to reconnect, a plugin that answers it too sends no
//! second "stop" ([`Output::claim_answer`]).
//!
//! Intentional difference from the C (#7993): once the output's destroy is past
//! its stop, no thread starts, for nobody would join it. A plugin that ends a
//! capture in its own destroy, or on a thread that this destroy joins, does the
//! end thread's work itself ([`Output::end_thread_refused`]), as when no thread
//! can be created. The encoders that never started are left to the destroy.
//! That caller may be on another thread than the destroy, which does not wait
//! for it. The plugin guarantees that the call returns before the output is
//! freed: its destroy, which libobs runs before it frees anything, joins the
//! plugin's threads. The same holds for every other call a plugin makes on its
//! output.
//!
//! Every read and write of the output goes through [`Output`], in the
//! original's order, so the private layout, the atomics, the threads, the
//! joins, the frame log, the stop parameters and the signals stay in C.
use crate::output_stop;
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
    /// `!data_capture_ending(output)`: the loaded
    /// `end_data_capture_thread_active` atomic. True for one caller at a time,
    /// until it called [`Output::set_end_thread_active`] (#7903).
    fn claim_shutdown(&mut self) -> bool;
    /// No C counterpart: true when the caller is to send "stop" (#7927).
    fn claim_answer(&mut self) -> bool;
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
    /// `os_atomic_set_bool(&output->data_active, false)`. True for the one
    /// caller that cleared it (#7903).
    fn clear_data_active(&mut self) -> bool;
    /// No C counterpart: true for the caller that cleared `data_active` when
    /// the output's destroy joins no thread any more (#7705).
    fn end_thread_refused(&mut self) -> bool;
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
    if !output.valid(END_DATA_CAPTURE) {
        return;
    }

    output.clear_starting();

    if !output.active() || !output.data_active() {
        end_inactive(output, signal);
        return;
    }

    if output.delay_active() {
        output.clear_delay_capturing();
        if output_stop::end_delay(output.delay_restart_refs()) {
            output.clear_delay_active();
        } else {
            output.signal_stopping();
            return;
        }
    }

    if !output.clear_data_active() {
        // Another caller ended this capture since the look above.
        end_inactive(output, signal);
        return;
    }

    if output_stop::has_video(output.flags()) {
        output.log_frame_info();
    }

    output.join_end_thread();

    // Before the thread starts: stopping the encoders clears the last
    // errors that "stop" reports (#2098).
    // The reset comes before the thread too: once it has run, a new start
    // can set its own code (#7086).
    let params = signal.then(|| {
        // A capture that ran is always answered.
        output.claim_answer();
        let params = output.stop_params();
        output.reset_stop_code();
        params
    });

    output.set_end_thread_active(true);
    if output.end_thread_refused() {
        output.run_end_thread();
    } else if output_stop::thread_failed(output.create_end_thread()) {
        output.warn_end_thread_failed();
        output.run_end_thread();
    } else {
        output.set_end_thread_joinable();
    }

    if let Some(params) = params {
        output.signal_stop(params);
    }
}

/// An end of an output whose data is not active: it never began, or it was
/// ended before.
fn end_inactive<O: Output>(output: &mut O, signal: bool) {
    if signal {
        // The output stopped before its data capture began: the
        // parameters are copied before the thread below starts, which
        // clears the encoders' last errors that "stop" reports (#2086).
        // Without the answer, the stopping event is its sender's as well.
        let params = output.claim_answer().then(|| {
            let params = output.stop_params();
            output.reset_stop_code();
            params
        });
        if !output.active() && output_stop::encoded(output.flags()) && output.claim_shutdown() {
            // A finished thread is still unjoined: this never waits.
            output.join_end_thread();
            output.set_end_thread_active(true);
            let ret = output.create_shutdown_thread();
            if output_stop::thread_failed(ret) {
                output.set_end_thread_active(false);
            } else {
                output.set_end_thread_joinable();
            }
        }
        if let Some(params) = params {
            output.signal_stop(params);
            output.signal_stopping();
        }
    }
}
