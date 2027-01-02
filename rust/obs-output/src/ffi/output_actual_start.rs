//! `obs_output_actual_start()` and `obs_output_actual_start_checked()`
//! (hidden, `rust-hidden.d`, #6252, #8092) over the live adapter
//! `libobs/obs-output-actual-start-fields.c.h`, which keeps the stopping
//! event wait, the stop code and last error writes, the `starting` atomic,
//! the starting-gate reads and warning, the plugin data read and the
//! plugin's start, the frame baseline, the restart reference load and drop,
//! each caption track's reset under its mutex and the reset lock entries in
//! C.
use crate::output_actual_start::{Output, actual_start, actual_start_checked};
use ::core::ffi::{c_long, c_void};

unsafe extern "C" {
    fn obs_output_actual_start_entry_wait_stopping(output: *mut c_void);
    fn obs_output_actual_start_entry_clear_stop_code(output: *mut c_void);
    fn obs_output_actual_start_entry_has_last_error(output: *const c_void) -> bool;
    fn obs_output_actual_start_entry_free_last_error(output: *mut c_void);
    fn obs_output_actual_start_entry_reset_lock();
    fn obs_output_actual_start_entry_reset_unlock();
    fn obs_output_actual_start_entry_starting(output: *const c_void) -> bool;
    fn obs_output_actual_start_entry_delay_active(output: *const c_void) -> bool;
    fn obs_output_actual_start_entry_warn_already_starting(output: *const c_void);
    fn obs_output_actual_start_entry_set_starting(output: *mut c_void, starting: bool);
    fn obs_output_actual_start_entry_has_data(output: *const c_void) -> bool;
    fn obs_output_actual_start_entry_plugin_start(output: *mut c_void) -> bool;
    fn obs_output_actual_start_entry_frame_baseline(output: *mut c_void);
    fn obs_output_actual_start_entry_restart_refs(output: *mut c_void) -> c_long;
    fn obs_output_actual_start_entry_drop_restart_ref(output: *mut c_void);
    fn obs_output_actual_start_entry_has_caption_track(output: *const c_void, idx: usize) -> bool;
    fn obs_output_actual_start_entry_reset_caption_track(output: *mut c_void, idx: usize);
}

/// The restart count as the core takes it.
#[cfg_attr(
    not(windows),
    expect(
        clippy::useless_conversion,
        reason = "c_long is i64 on LP64; i32 on Windows needs the widening"
    )
)]
fn widen(refs: c_long) -> i64 {
    i64::from(refs)
}

/// The caller's live output.
struct Live(*mut c_void);

impl Output for Live {
    fn wait_stopping(&mut self) {
        // SAFETY: the output is the caller's live one.
        unsafe { super::output_actual_stop::end_idle_stop(self.0) }
        // SAFETY: the output is the caller's live one; the adapter waits on
        // its stopping event.
        unsafe { obs_output_actual_start_entry_wait_stopping(self.0) }
    }
    fn forget_stop(&mut self) {
        // SAFETY: as in wait_stopping().
        unsafe { super::output_threads::started(self.0) }
    }
    fn clear_stop_code(&mut self) {
        // SAFETY: as in wait_stopping(); the reason lives as long as the
        // output (#7884).
        match unsafe { crate::ffi::output_threads::stop_code(self.0) } {
            Some((code, mut field)) => code.start(&mut field),
            // SAFETY: as in wait_stopping().
            None => unsafe { obs_output_actual_start_entry_clear_stop_code(self.0) },
        }
    }
    fn has_last_error(&mut self) -> bool {
        // SAFETY: as in wait_stopping().
        unsafe { obs_output_actual_start_entry_has_last_error(self.0) }
    }
    fn free_last_error(&mut self) {
        // SAFETY: as in wait_stopping(); the message is set, and the
        // adapter frees it and clears the field.
        unsafe { obs_output_actual_start_entry_free_last_error(self.0) }
    }
    fn reset_lock(&mut self) {
        // SAFETY: the adapter takes libobs's recursive video reset lock;
        // it holds no output-specific state.
        unsafe { obs_output_actual_start_entry_reset_lock() }
    }
    fn reset_unlock(&mut self) {
        // SAFETY: balances reset_lock() on every path after it is taken.
        unsafe { obs_output_actual_start_entry_reset_unlock() }
    }
    fn starting(&mut self) -> bool {
        // SAFETY: as in wait_stopping(); the adapter loads the atomic.
        unsafe { obs_output_actual_start_entry_starting(self.0) }
    }
    fn delay_active(&mut self) -> bool {
        // SAFETY: as in wait_stopping(); the adapter reads the atomic.
        unsafe { obs_output_actual_start_entry_delay_active(self.0) }
    }
    fn warn_already_starting(&mut self) {
        // SAFETY: as in wait_stopping(); the adapter logs the output's name.
        unsafe { obs_output_actual_start_entry_warn_already_starting(self.0) }
    }
    fn set_starting(&mut self, starting: bool) {
        // SAFETY: as in wait_stopping(); the adapter stores the atomic.
        unsafe { obs_output_actual_start_entry_set_starting(self.0, starting) }
    }
    fn has_data(&mut self) -> bool {
        // SAFETY: as in wait_stopping().
        unsafe { obs_output_actual_start_entry_has_data(self.0) }
    }
    fn plugin_start(&mut self) -> bool {
        // SAFETY: as in wait_stopping(); the output has plugin data, and
        // the plugin's start is its own, as the C called it.
        unsafe { obs_output_actual_start_entry_plugin_start(self.0) }
    }
    fn take_frame_baseline(&mut self) {
        // SAFETY: as in wait_stopping(); the adapter reads the core's video
        // stats into the output.
        unsafe { obs_output_actual_start_entry_frame_baseline(self.0) }
    }
    fn delay_restart_refs(&mut self) -> i64 {
        // SAFETY: as in wait_stopping(); the adapter loads the atomic.
        widen(unsafe { obs_output_actual_start_entry_restart_refs(self.0) })
    }
    fn drop_restart_ref(&mut self) {
        // SAFETY: as in wait_stopping(); the adapter decrements the atomic.
        unsafe { obs_output_actual_start_entry_drop_restart_ref(self.0) }
    }
    fn has_caption_track(&mut self, idx: usize) -> bool {
        // SAFETY: as in wait_stopping(); the core passes only slots below
        // MAX_OUTPUT_VIDEO_ENCODERS.
        unsafe { obs_output_actual_start_entry_has_caption_track(self.0, idx) }
    }
    fn reset_caption_track(&mut self, idx: usize) {
        // SAFETY: as in has_caption_track(); the slot holds a track, which
        // the adapter resets under its own mutex.
        unsafe { obs_output_actual_start_entry_reset_caption_track(self.0, idx) }
    }
}

/// `bool obs_output_actual_start(obs_output_t *output)`.
///
/// # Safety
/// The output is live and not NULL, as the C requires.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_output_actual_start(output: *mut c_void) -> bool {
    actual_start(&mut Live(output))
}

/// `bool obs_output_actual_start_checked(obs_output_t *output)`.
///
/// # Safety
/// The output is live and not NULL, as the C requires.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_output_actual_start_checked(output: *mut c_void) -> bool {
    actual_start_checked(&mut Live(output))
}
