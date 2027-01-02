//! `obs_output_actual_stop()` (hidden, `rust-hidden.d`, #6256) over the
//! live adapter `libobs/obs-output-actual-stop-fields.c.h`, which keeps the
//! stopping and reconnect events, the unpause, every other atomic and field, the plugin's stop, the capture end, the "stop"
//! signal, each caption track's frees under its mutex and the keyframe
//! tracking clear in C. The stop guard and the wait for the reconnect thread
//! are [`super::output_threads`]'s.
use super::output_threads;
use crate::output_actual_stop::{Output, actual_stop, finish_reconnect, shutdown_stop};
use crate::output_threads::{Answers, Reconnect};
use ::core::ffi::c_void;

unsafe extern "C" {
    fn obs_output_actual_start_entry_starting(output: *const c_void) -> bool;
    fn obs_output_actual_stop_entry_stopping(output: *const c_void) -> bool;
    fn obs_output_actual_stop_entry_unpause(output: *mut c_void);
    fn obs_output_actual_stop_entry_reset_stopping(output: *mut c_void);
    fn obs_output_actual_stop_entry_reconnecting(output: *const c_void) -> bool;
    fn obs_output_actual_stop_entry_delay_active(output: *const c_void) -> bool;
    fn obs_output_actual_stop_entry_signal_reconnect_stop(output: *mut c_void);
    fn obs_output_actual_stop_entry_active(output: *const c_void) -> bool;
    fn obs_output_actual_stop_entry_data_active(output: *mut c_void) -> bool;
    fn obs_output_actual_stop_entry_delay_capturing(output: *const c_void) -> bool;
    fn obs_output_actual_stop_entry_delivered_packet(output: *mut c_void) -> bool;
    fn obs_output_actual_stop_entry_waits_for_video(output: *mut c_void) -> bool;
    fn obs_output_actual_stop_entry_flags(output: *const c_void) -> u32;
    fn obs_output_actual_stop_entry_has_data(output: *const c_void) -> bool;
    fn obs_output_actual_stop_entry_clear_delay_active(output: *mut c_void);
    fn obs_output_actual_stop_entry_clear_delay_capturing(output: *mut c_void);
    fn obs_output_actual_stop_entry_set_stop_success(output: *mut c_void);
    fn obs_output_actual_stop_entry_end_data_capture(output: *mut c_void);
    fn obs_output_actual_stop_entry_signal_stopping(output: *mut c_void);
    fn obs_output_actual_stop_entry_plugin_stop(output: *mut c_void, ts: u64);
    fn obs_output_actual_stop_entry_signal_stop(output: *mut c_void);
    fn obs_output_actual_stop_entry_clear_starting(output: *mut c_void);
    fn obs_output_actual_stop_entry_has_caption_track(output: *const c_void, idx: usize) -> bool;
    fn obs_output_actual_stop_entry_free_captions(output: *mut c_void, idx: usize);
    fn obs_output_actual_stop_entry_clear_keyframe_tracking(output: *mut c_void);
    fn obs_output_actual_stop_entry_join_end_data_capture(output: *mut c_void);
}

/// The caller's live output.
struct Live(*mut c_void);

impl Live {
    /// Nothing of the output runs (#8298). An output that connects is
    /// starting, and ends its stop itself.
    fn idle(&mut self) -> bool {
        !self.active()
            && !self.data_active()
            && !self.delay_active()
            && !self.reconnecting()
            // SAFETY: the output is the caller's live one; the adapter loads
            // the atomic.
            && !unsafe { obs_output_actual_start_entry_starting(self.0) }
    }
}

/// The next start of the output, or its destroy, is about to wait for the
/// stopping event. A stop that nothing ends leaves it reset for good, so it is
/// signalled here (#8298).
///
/// # Safety
/// `output` is the caller's live output.
pub(crate) unsafe fn end_idle_stop(output: *mut c_void) {
    // SAFETY: the caller's.
    if unsafe { output_threads::answers(output) }.is_some_and(Answers::has_no_end) {
        // SAFETY: as above.
        unsafe { obs_output_actual_stop_entry_signal_stopping(output) }
    }
}

impl Output for Live {
    fn begin_stop(&mut self) -> bool {
        // SAFETY: the output is the caller's live one.
        unsafe { output_threads::stop_word(self.0) }.begin()
    }
    fn take_stop(&mut self) {
        // SAFETY: as in begin_stop().
        unsafe { output_threads::take_stop(self.0) }
    }
    fn defer_forced_stop(&mut self) -> bool {
        // SAFETY: as in begin_stop().
        unsafe { output_threads::stop_word(self.0) }.defer_forced()
    }
    fn end_stop(&mut self) -> bool {
        // SAFETY: as in begin_stop(): this stop holds the guard until the
        // step inside, its last access to the output (#7032).
        unsafe { output_threads::stop_word(self.0) }.end()
    }
    fn stopping(&mut self) -> bool {
        // SAFETY: the output is the caller's live one; the adapter tries its
        // stopping event.
        unsafe { obs_output_actual_stop_entry_stopping(self.0) }
    }
    fn unpause(&mut self) {
        // SAFETY: as in stopping(); the adapter calls obs_output_pause().
        unsafe { obs_output_actual_stop_entry_unpause(self.0) }
    }
    fn reset_stopping(&mut self) {
        // SAFETY: as in stopping().
        let answers = unsafe { output_threads::answers(self.0) };
        // Before the reset: what ends the stop would signal the event.
        let idle = answers.is_some() && self.idle();
        // SAFETY: as in stopping().
        unsafe { obs_output_actual_stop_entry_reset_stopping(self.0) }
        if let Some(answers) = answers {
            answers.resets_event(idle);
        }
    }
    fn reconnecting(&mut self) -> bool {
        // SAFETY: as in stopping(); the adapter loads the atomic.
        unsafe { obs_output_actual_stop_entry_reconnecting(self.0) }
    }
    fn delay_active(&mut self) -> bool {
        // SAFETY: as in reconnecting().
        unsafe { obs_output_actual_stop_entry_delay_active(self.0) }
    }
    fn signal_reconnect_stop(&mut self) {
        // SAFETY: as in stopping(); the adapter signals the reconnect event.
        unsafe { obs_output_actual_stop_entry_signal_reconnect_stop(self.0) }
    }
    fn wait_reconnect_thread(&mut self) {
        // SAFETY: as in stopping().
        unsafe { output_threads::wait_current_attempt(self.0) }
    }
    fn active(&mut self) -> bool {
        // SAFETY: as in reconnecting().
        unsafe { obs_output_actual_stop_entry_active(self.0) }
    }
    fn data_active(&mut self) -> bool {
        // SAFETY: as in reconnecting().
        unsafe { obs_output_actual_stop_entry_data_active(self.0) }
    }
    fn delay_capturing(&mut self) -> bool {
        // SAFETY: as in reconnecting().
        unsafe { obs_output_actual_stop_entry_delay_capturing(self.0) }
    }
    fn delivered_packet(&mut self) -> bool {
        // SAFETY: as in reconnecting().
        unsafe { obs_output_actual_stop_entry_delivered_packet(self.0) }
    }
    fn waits_for_video(&mut self) -> bool {
        // SAFETY: as in stopping(); the adapter reads the encoder slots and
        // takes the interleaver's mutex, which no caller of a stop without a
        // delivered packet holds.
        unsafe { obs_output_actual_stop_entry_waits_for_video(self.0) }
    }
    fn flags(&mut self) -> u32 {
        // SAFETY: as in stopping().
        unsafe { obs_output_actual_stop_entry_flags(self.0) }
    }
    fn has_data(&mut self) -> bool {
        // SAFETY: as in stopping().
        unsafe { obs_output_actual_stop_entry_has_data(self.0) }
    }
    fn clear_delay_active(&mut self) {
        // SAFETY: as in stopping(); the adapter stores the atomic.
        unsafe { obs_output_actual_stop_entry_clear_delay_active(self.0) }
    }
    fn clear_delay_capturing(&mut self) {
        // SAFETY: as in clear_delay_active().
        unsafe { obs_output_actual_stop_entry_clear_delay_capturing(self.0) }
    }
    fn set_stop_success(&mut self) {
        // SAFETY: as in stopping(); the reason lives as long as the output
        // (#7884).
        match unsafe { output_threads::stop_code(self.0) } {
            Some((code, mut field)) => code.succeed(&mut field),
            // SAFETY: as in stopping().
            None => unsafe { obs_output_actual_stop_entry_set_stop_success(self.0) },
        }
    }
    fn ask(&mut self, in_progress: bool) {
        // SAFETY: as in stopping().
        if let Some(answers) = unsafe { output_threads::answers(self.0) } {
            answers.ask(in_progress);
        }
    }
    fn settle(&mut self, was_reconnecting: bool, ending: bool, stopping: bool) -> bool {
        // SAFETY: as in stopping().
        match unsafe { output_threads::answers(self.0) } {
            // Read again, now that the end thread cannot pass unseen.
            Some(answers) => answers.settle(was_reconnecting, || ending && self.active()),
            None => was_reconnecting && stopping && !ending,
        }
    }
    fn end_data_capture(&mut self) {
        // SAFETY: as in stopping(); the adapter calls
        // obs_output_end_data_capture().
        unsafe { obs_output_actual_stop_entry_end_data_capture(self.0) }
    }
    fn signal_stopping(&mut self) {
        // SAFETY: as in stopping().
        unsafe { obs_output_actual_stop_entry_signal_stopping(self.0) }
    }
    fn plugin_stop(&mut self, ts: u64) {
        // SAFETY: as in stopping(); the output has plugin data, and the
        // plugin's stop is its own, as the C called it.
        unsafe { obs_output_actual_stop_entry_plugin_stop(self.0, ts) }
    }
    fn signal_stop(&mut self) {
        // SAFETY: as in stopping(); the adapter sends "stop".
        unsafe { obs_output_actual_stop_entry_signal_stop(self.0) }
    }
    fn clear_starting(&mut self) {
        // SAFETY: as in clear_delay_active().
        unsafe { obs_output_actual_stop_entry_clear_starting(self.0) }
    }
    fn has_caption_track(&mut self, idx: usize) -> bool {
        // SAFETY: as in stopping(); the core passes only slots below
        // MAX_OUTPUT_VIDEO_ENCODERS.
        unsafe { obs_output_actual_stop_entry_has_caption_track(self.0, idx) }
    }
    fn free_captions(&mut self, idx: usize) {
        // SAFETY: as in has_caption_track(); the slot holds a track, whose
        // captions the adapter frees under its own mutex.
        unsafe { obs_output_actual_stop_entry_free_captions(self.0, idx) }
    }
    fn clear_keyframe_tracking(&mut self) {
        // SAFETY: as in stopping().
        unsafe { obs_output_actual_stop_entry_clear_keyframe_tracking(self.0) }
    }
    fn join_end_capture(&mut self) {
        // SAFETY: as in stopping(); the adapter joins the end-capture thread
        // only when it is still joinable.
        unsafe { obs_output_actual_stop_entry_join_end_data_capture(self.0) }
    }
}

/// Marks an output whose connection dropped as reconnecting, with `begin`, and
/// returns true; or finds that it was told to stop, and sends the "stop" that
/// is missing, if nobody else will (#7880).
///
/// # Safety
/// `output` is live and not NULL.
pub(crate) unsafe fn begin_reconnect(output: *mut c_void, begin: impl FnOnce()) -> bool {
    // SAFETY: the caller's.
    let Some(answers) = (unsafe { output_threads::answers(output) }) else {
        begin();
        return true;
    };
    match answers.reconnect(begin, || Live(output).active()) {
        Reconnect::Begun => true,
        Reconnect::Refused { finish } => {
            if finish {
                finish_reconnect(&mut Live(output));
            }
            false
        }
    }
}

/// Sends the "stop" that a stop waits for, on the end-capture thread (#7927).
///
/// # Safety
/// `output` is live and not NULL.
pub(crate) unsafe fn finish_owed_stop(output: *mut c_void) {
    // SAFETY: the caller's.
    let owed = unsafe { output_threads::answers(output) }.is_some_and(|a| a.take_owed());
    if owed {
        finish_reconnect(&mut Live(output));
    }
}

/// `void obs_output_actual_stop(obs_output_t *output, bool force, uint64_t ts)`.
///
/// # Safety
/// The output is live and not NULL, as the C requires.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_output_actual_stop(output: *mut c_void, force: bool, ts: u64) {
    // SAFETY: the caller's.
    let _using = unsafe { output_threads::call(output) };
    actual_stop(&mut Live(output), force, ts);
}

/// `void obs_output_shutdown_stop(obs_output_t *output)` (#7577).
///
/// # Safety
/// The output is live and not NULL, as the C requires.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_output_shutdown_stop(output: *mut c_void) {
    // SAFETY: the caller's.
    let _using = unsafe { output_threads::call(output) };
    shutdown_stop(&mut Live(output));
}
