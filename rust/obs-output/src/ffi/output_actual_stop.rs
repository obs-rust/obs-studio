//! `obs_output_actual_stop()` (hidden, `rust-hidden.d`, #6256) over the
//! live adapter `libobs/obs-output-actual-stop-fields.c.h`, which keeps the
//! stopping and reconnect events, the unpause, the reconnect thread's join,
//! every atomic and field, the plugin's stop, the capture end, the "stop"
//! signal, each caption track's frees under its mutex and the keyframe
//! tracking clear in C.
use crate::output_actual_stop::{Output, actual_stop, shutdown_stop};
use ::core::ffi::c_void;

unsafe extern "C" {
    fn obs_output_actual_stop_entry_begin_stop(output: *mut c_void) -> bool;
    fn obs_output_actual_stop_entry_take_stop(output: *mut c_void);
    fn obs_output_actual_stop_entry_defer_forced_stop(output: *mut c_void) -> bool;
    fn obs_output_actual_stop_entry_end_stop(output: *mut c_void) -> bool;
    fn obs_output_actual_stop_entry_stopping(output: *const c_void) -> bool;
    fn obs_output_actual_stop_entry_unpause(output: *mut c_void);
    fn obs_output_actual_stop_entry_reset_stopping(output: *mut c_void);
    fn obs_output_actual_stop_entry_reconnecting(output: *const c_void) -> bool;
    fn obs_output_actual_stop_entry_delay_active(output: *const c_void) -> bool;
    fn obs_output_actual_stop_entry_signal_reconnect_stop(output: *mut c_void);
    fn obs_output_actual_stop_entry_reconnect_thread_active(output: *const c_void) -> bool;
    fn obs_output_actual_stop_entry_join_reconnect_thread(output: *mut c_void);
    fn obs_output_actual_stop_entry_active(output: *const c_void) -> bool;
    fn obs_output_actual_stop_entry_data_active(output: *mut c_void) -> bool;
    fn obs_output_actual_stop_entry_delay_capturing(output: *const c_void) -> bool;
    fn obs_output_actual_stop_entry_delivered_packet(output: *mut c_void) -> bool;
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

impl Output for Live {
    fn begin_stop(&mut self) -> bool {
        // SAFETY: the output is the caller's live one; the adapter exchanges
        // its stop_state atomic.
        unsafe { obs_output_actual_stop_entry_begin_stop(self.0) }
    }
    fn take_stop(&mut self) {
        // SAFETY: as in begin_stop(); the adapter waits on and exchanges the
        // same atomic.
        unsafe { obs_output_actual_stop_entry_take_stop(self.0) }
    }
    fn defer_forced_stop(&mut self) -> bool {
        // SAFETY: as in begin_stop(); the adapter stores and exchanges the
        // guard's atomics.
        unsafe { obs_output_actual_stop_entry_defer_forced_stop(self.0) }
    }
    fn end_stop(&mut self) -> bool {
        // SAFETY: as in defer_forced_stop().
        unsafe { obs_output_actual_stop_entry_end_stop(self.0) }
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
        unsafe { obs_output_actual_stop_entry_reset_stopping(self.0) }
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
    fn reconnect_thread_active(&mut self) -> bool {
        // SAFETY: as in stopping().
        unsafe { obs_output_actual_stop_entry_reconnect_thread_active(self.0) }
    }
    fn join_reconnect_thread(&mut self) {
        // SAFETY: as in stopping(); the reconnect thread runs, and the
        // adapter joins it, as the C did.
        unsafe { obs_output_actual_stop_entry_join_reconnect_thread(self.0) }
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
        // SAFETY: as in stopping().
        unsafe { obs_output_actual_stop_entry_set_stop_success(self.0) }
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

/// `void obs_output_actual_stop(obs_output_t *output, bool force, uint64_t ts)`.
///
/// # Safety
/// The output is live and not NULL, as the C requires.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_output_actual_stop(output: *mut c_void, force: bool, ts: u64) {
    actual_stop(&mut Live(output), force, ts);
}

/// `void obs_output_shutdown_stop(obs_output_t *output)` (#7577).
///
/// # Safety
/// The output is live and not NULL, as the C requires.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_output_shutdown_stop(output: *mut c_void) {
    shutdown_stop(&mut Live(output));
}
