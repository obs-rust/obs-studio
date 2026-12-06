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

/// `obs_output_actual_stop(output, force, ts)`.
pub fn actual_stop<O: Output>(output: &mut O, force: bool, ts: u64) {
    let _ = (output, force, ts);
    todo!("obs_output_actual_stop")
}
