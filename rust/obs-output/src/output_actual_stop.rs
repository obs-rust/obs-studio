//! `obs_output_actual_stop()` (`libobs/obs-output-actual-stop.c.h`,
//! #6256).
//!
//! An unforced stop that finds a stop already in progress returns before
//! any side effect. Otherwise the output is unpaused and its stopping event
//! reset; a reconnect wait is told to stop and its thread joined when it
//! runs. The route is the [`plan`](crate::output_stop::plan) on the flags
//! read there: a forced stop of a delayed output ends the delay and its
//! capture first, and the plugin's stop runs only with plugin data and
//! while the plan calls it. After the plugin's stop the plan is asked again
//! on the state the plugin left (#3739, #3799): it may end the capture, and
//! a stop made while the output waited to reconnect is finished (success,
//! the "stop" signal, the stopping event). Without the plugin's stop, a
//! reconnect wait is finished the same way. Every stop that goes on clears
//! `starting`, frees each caption track's queued captions and clears the
//! keyframe group tracking.
//!
//! Every read and write of the output goes through [`Output`], in the
//! original's order, so the private layout, the events, the reconnect
//! thread, the plugin call, the capture end, the signal, the atomics and the
//! caption mutexes stay in C.
use crate::output_slots::MAX_OUTPUT_VIDEO_ENCODERS;
use crate::output_stop::{StopPlan, encoded, plan};

/// One output, as `obs_output_actual_stop()` sees it.
pub trait Output {
    /// `stopping(output)`: a stop is in progress (the stopping event is not
    /// signalled).
    fn stopping(&mut self) -> bool;
    /// `obs_output_pause(output, false)`.
    fn unpause(&mut self);
    /// `os_event_reset(output->stopping_event)`.
    fn reset_stopping(&mut self);
    /// `reconnecting(output)`.
    fn reconnecting(&mut self) -> bool;
    /// `delay_active(output)`.
    fn delay_active(&mut self) -> bool;
    /// `os_event_signal(output->reconnect_stop_event)`.
    fn signal_reconnect_stop(&mut self);
    /// `output->reconnect_thread_active`.
    fn reconnect_thread_active(&mut self) -> bool;
    /// `pthread_join(output->reconnect_thread, NULL)`.
    fn join_reconnect_thread(&mut self);
    /// `active(output)`.
    fn active(&mut self) -> bool;
    /// `data_active(output)`.
    fn data_active(&mut self) -> bool;
    /// `delay_capturing(output)`.
    fn delay_capturing(&mut self) -> bool;
    /// `os_atomic_load_bool(&output->delivered_packet)`.
    fn delivered_packet(&mut self) -> bool;
    /// `output->info.flags`.
    fn flags(&mut self) -> u32;
    /// `output->context.data` is not NULL.
    fn has_data(&mut self) -> bool;
    /// `os_atomic_set_bool(&output->delay_active, false)`.
    fn clear_delay_active(&mut self);
    /// `os_atomic_set_bool(&output->delay_capturing, false)`.
    fn clear_delay_capturing(&mut self);
    /// `output->stop_code = OBS_OUTPUT_SUCCESS`.
    fn set_stop_success(&mut self);
    /// `obs_output_end_data_capture(output)`.
    fn end_data_capture(&mut self);
    /// `os_event_signal(output->stopping_event)`.
    fn signal_stopping(&mut self);
    /// `output->info.stop(output->context.data, ts)`.
    fn plugin_stop(&mut self, ts: u64);
    /// `signal_stop(output)`: the "stop" signal with the stop parameters.
    fn signal_stop(&mut self);
    /// `os_atomic_set_bool(&output->starting, false)`.
    fn clear_starting(&mut self);
    /// `output->caption_tracks[idx]` is not NULL.
    fn has_caption_track(&mut self, idx: usize) -> bool;
    /// Under the track's `caption_mutex`: every queued caption freed, head
    /// to tail, leaving the tail at the last one's `next` (NULL).
    fn free_captions(&mut self, idx: usize);
    /// `da_clear(output->keyframe_group_tracking)`.
    fn clear_keyframe_tracking(&mut self);
}

/// The plan's four steps; a refusal (which the caller rules out first, as
/// the C does) takes none.
fn steps(plan: StopPlan) -> (bool, bool, bool, bool) {
    match plan {
        StopPlan::Refuse => (false, false, false, false),
        StopPlan::Stop {
            end_delay,
            call_stop,
            end_capture,
            reconnect_finish,
        } => (end_delay, call_stop, end_capture, reconnect_finish),
    }
}

/// Success, the "stop" signal and the stopping event: the finish of a stop
/// made while the output waited to reconnect.
fn finish_reconnect<O: Output>(output: &mut O) {
    output.set_stop_success();
    output.signal_stop();
    output.signal_stopping();
}

/// `obs_output_actual_stop(output, force, ts)`.
pub fn actual_stop<O: Output>(output: &mut O, force: bool, ts: u64) {
    let was_stopping = output.stopping();
    if was_stopping && !force {
        return;
    }

    output.unpause();
    output.reset_stopping();

    let was_reconnecting = output.reconnecting() && !output.delay_active();
    if output.reconnecting() {
        output.signal_reconnect_stop();
        if output.reconnect_thread_active() {
            output.join_reconnect_thread();
        }
    }

    let active = output.active();
    let data_active = output.data_active();
    let delay_active = output.delay_active();
    let delay_capturing = output.delay_capturing();
    let delivered_packet = output.delivered_packet();
    let stop_encoded = encoded(output.flags());
    let has_data = output.has_data();
    let (end_delay, call_stop, _, reconnect_finish) = steps(plan(
        was_stopping,
        force,
        active,
        data_active,
        delay_active,
        delay_capturing,
        delivered_packet,
        was_reconnecting,
        stop_encoded,
        has_data,
    ));

    if end_delay {
        output.clear_delay_active();
        output.clear_delay_capturing();
        output.set_stop_success();
        output.end_data_capture();
        output.signal_stopping();
    }

    if output.has_data() && call_stop {
        output.plugin_stop(ts);

        // Asked again on the state the plugin's stop left (#3739, #3799);
        // `force` and `delay_capturing` pinned, as the C does.
        let stopping = output.stopping();
        let active = output.active();
        let data_active = output.data_active();
        let delay_active = output.delay_active();
        let delivered_packet = output.delivered_packet();
        let stop_encoded = encoded(output.flags());
        let (_, _, end_capture, reconnect_finish) = steps(plan(
            stopping,
            true,
            active,
            data_active,
            delay_active,
            true,
            delivered_packet,
            was_reconnecting,
            stop_encoded,
            true,
        ));

        if end_capture {
            output.end_data_capture();
        }
        if reconnect_finish {
            finish_reconnect(output);
        }
    } else if reconnect_finish {
        finish_reconnect(output);
    }

    output.clear_starting();

    for idx in 0..MAX_OUTPUT_VIDEO_ENCODERS {
        if output.has_caption_track(idx) {
            output.free_captions(idx);
        }
    }

    output.clear_keyframe_tracking();
}
