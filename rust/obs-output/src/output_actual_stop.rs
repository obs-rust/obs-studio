//! `obs_output_actual_stop()` (`libobs/obs-output-actual-stop.c.h`,
//! #6256).
//!
//! An unforced stop that finds a stop already in progress returns before
//! any side effect. Otherwise the output is unpaused, a reconnect wait is
//! told to stop and its thread waited for (#7653), and then the
//! stopping event is reset, unless the look found it already reset (#7577). The
//! route is the [`plan`](crate::output_stop::plan) on the flags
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
//!
//! Intentional difference from the C (#7927): the C finishes a stop made while
//! the output waited to reconnect only if the capture had ended when it looked,
//! and otherwise nobody did. Here [`Output::settle`] leaves that finish to the
//! end-capture thread, so "stop" is sent, and sent once: not after a plugin
//! that answered, and a plugin that answers later sends no second one.
//!
//! One stop of an output runs at a time (#6491). An encoder error
//! force-stops its outputs from the encode thread while a stop from the UI,
//! a script or obs-websocket may be running, and two stops at once ran the
//! plugin's stop twice and freed the keyframe tracking twice. A stop first
//! takes the output's "stop running" flag. A second unforced stop returns:
//! one is running. A forced one marks itself pending and returns, and the
//! running stop runs it next (forced, timestamp 0), as if it had come a
//! moment later. Nothing waits, so there is no lock order with the
//! encoder's `outputs_mutex`, which the encode thread holds. A pending
//! forced stop runs only while the output still has something to end: it
//! is still stopping, or still active. Once the stop before it finished
//! (the stopping event is signalled, and the end-capture thread cleared
//! `active` before it signalled), running it would reset the stopping event
//! with nothing to signal it again, so the output's destroy would wait
//! forever (#6678). A delayed output's end of capture that keeps the delay
//! for a restart signals the stopping event while the output is still
//! active: the pending forced stop ends the delay there (#6682).
use crate::output_slots::MAX_OUTPUT_VIDEO_ENCODERS;
use crate::output_stop::{StopPlan, encoded, plan};

/// One output, as `obs_output_actual_stop()` sees it.
pub trait Output {
    /// Takes the output's `stop_state` (#6491): true when no stop was
    /// running, so this one runs.
    fn begin_stop(&mut self) -> bool;
    /// Takes the output's `stop_state`, waiting for a running stop to end
    /// first (`obs_output_shutdown_stop()`, #7577).
    fn take_stop(&mut self);
    /// Marks a forced stop pending for the running stop, in one exchange
    /// that takes `stop_state` if that stop already ended: true when this
    /// caller runs it.
    fn defer_forced_stop(&mut self) -> bool;
    /// Ends a stop that holds `stop_state`: true when a forced stop came
    /// in while it ran, which the caller runs next, still holding it. When
    /// false, the exchange that cleared the state was the stop's last
    /// access to the output, which may be freed from then on (#7032).
    fn end_stop(&mut self) -> bool;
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
    /// `obs_output_reconnect_thread_wait_current(output)`: until the current
    /// reconnect thread, if there is one, cleared its flag (#7653).
    fn wait_reconnect_thread(&mut self);
    /// `active(output)`.
    fn active(&mut self) -> bool;
    /// `data_active(output)`.
    fn data_active(&mut self) -> bool;
    /// `delay_capturing(output)`.
    fn delay_capturing(&mut self) -> bool;
    /// `os_atomic_load_bool(&output->delivered_packet)`.
    fn delivered_packet(&mut self) -> bool;
    /// Of an output that got no packet yet, only the video is missing: its
    /// encoder still fills its lookahead (#8296).
    fn waits_for_video(&mut self) -> bool;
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
    /// No C counterpart: a stop begins, `in_progress` when another one has not
    /// ended (#7927).
    fn ask(&mut self, in_progress: bool);
    /// The stop is over but for its "stop", which this one sends when true;
    /// false when the plugin or the end-capture thread does, or none is
    /// missing (#7927). `ending` is `active(output)` and `stopping` is
    /// `stopping(output)`, as the plugin's stop left them; the C asks
    /// `was_reconnecting && stopping && !ending`. An end thread that finished
    /// before this stop looked signalled the event, so `stopping` alone cannot
    /// tell that the stop was answered. True as well for a reconnect that was
    /// given up while this stop ran (#7880).
    fn settle(&mut self, was_reconnecting: bool, ending: bool, stopping: bool) -> bool;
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
    /// `join_end_data_capture_thread(output)`: the end-capture thread of a
    /// stop before this one, joined when it is still joinable (#7577).
    fn join_end_capture(&mut self);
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
pub fn finish_reconnect<O: Output>(output: &mut O) {
    output.set_stop_success();
    output.signal_stop();
    output.signal_stopping();
}

/// `obs_output_actual_stop(output, force, ts)`: one stop at a time
/// (#6491), a forced stop that came in meanwhile right after.
pub fn actual_stop<O: Output>(output: &mut O, force: bool, ts: u64) {
    if output.begin_stop() {
        stop_once(output, force, ts);
    } else if !force || !output.defer_forced_stop() {
        return;
    }
    run_pending(output);
}

/// `obs_output_shutdown_stop(output)` (#7577): the forced stop
/// `obs_shutdown()` gives an output still alive before it stops video and
/// audio. Like [`actual_stop`] forced, except that it waits for a stop
/// already running to end instead of leaving itself to that stop, and that
/// before each look (its own stop's, then each forced stop that came in
/// while it ran) it joins the end-capture thread of the stop before it. A
/// delayed output's end signals the stopping event before its thread clears
/// `active` and signals it again: after the join the look reads where that
/// end left the output, so a stop never resets the event after its last
/// signal. A stop runs only while the output still has something to end
/// (stopping, active, or waiting to reconnect), asked once the stop is
/// taken (#6678), and runs on the stopping event the look read, so an end
/// that lands after the look is not undone.
pub fn shutdown_stop<O: Output>(output: &mut O) {
    output.take_stop();
    loop {
        output.join_end_capture();
        let was_stopping = output.stopping();
        if was_stopping || output.active() || output.reconnecting() {
            stop_seen(output, true, 0, was_stopping);
        }
        if !output.end_stop() {
            break;
        }
    }
}

/// Ends the stop this thread holds, running each forced stop that came in
/// meanwhile while the output still has something to end. The stop runs on
/// the stopping event this look read, so an end that lands after the look
/// is not undone (#7577).
fn run_pending<O: Output>(output: &mut O) {
    while output.end_stop() {
        let was_stopping = output.stopping();
        if was_stopping || output.active() {
            stop_seen(output, true, 0, was_stopping);
        }
    }
}

/// One stop, as the original ran it before #6491.
fn stop_once<O: Output>(output: &mut O, force: bool, ts: u64) {
    let was_stopping = output.stopping();
    stop_seen(output, force, ts, was_stopping);
}

/// One stop, on the stopping event as the caller read it. The event is
/// reset only when that read found it signalled: a stop still in progress
/// leaves it reset until its end signals it, so resetting it again does
/// nothing, except when that end lands between the read and the reset (the
/// end-capture thread does not take `stop_state`): the reset would undo the
/// end's signal, and a wait on the event would block forever (#7577).
fn stop_seen<O: Output>(output: &mut O, force: bool, ts: u64, was_stopping: bool) {
    if was_stopping && !force {
        return;
    }
    output.ask(was_stopping);

    output.unpause();

    // The reconnect wait is stopped and its thread waited for before the
    // reset: a retry that already left its capture wait starts the output
    // next, and that start first waits on the stopping event. Reset before
    // the wait, nothing would signal it, and the wait would never return
    // (#7577). A wait, not a join: the thread releases itself (#7653).
    let was_reconnecting = output.reconnecting() && !output.delay_active();
    if output.reconnecting() {
        output.signal_reconnect_stop();
        output.wait_reconnect_thread();
    }

    if !was_stopping {
        output.reset_stopping();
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
        let (_, _, end_capture, _) = steps(plan(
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

        // Not while the first video packet is still to come (#8296): the
        // recording would be lost. A forced stop does not wait for it.
        if end_capture && (force || !output.waits_for_video()) {
            output.end_data_capture();
        }
        // After that end, which is an answer.
        if output.settle(was_reconnecting, active, stopping) {
            finish_reconnect(output);
        }
    } else if output.settle(reconnect_finish, !reconnect_finish, true) {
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
