//! `obs_output_signal_stop()` (`EXPORT`, #6244) over the live adapter
//! `libobs/obs-output-signal-stop-fields.c.h`, which keeps the NULL check
//! and its diagnostic, the stop code store, the retry setting, the reconnect
//! callback, every atomic on `reconnecting` and the delay, the capture ends
//! and the reconnect in C.
use crate::output_signal_stop::{Output, signal_stop};
use ::core::ffi::{CStr, c_char, c_int, c_void};

unsafe extern "C" {
    fn obs_output_signal_stop_entry_valid(output: *const c_void, func: *const c_char) -> bool;
    pub(super) fn obs_output_signal_stop_entry_set_stop_code(output: *mut c_void, code: c_int);
    fn obs_output_signal_stop_entry_retry_max(output: *const c_void) -> c_int;
    fn obs_output_signal_stop_entry_check_reconnect_cb(output: *mut c_void, code: c_int) -> bool;
    fn obs_output_signal_stop_entry_reconnecting(output: *const c_void) -> bool;
    fn obs_output_signal_stop_entry_delay_active(output: *const c_void) -> bool;
    fn obs_output_signal_stop_entry_add_delay_restart_ref(output: *mut c_void);
    fn obs_output_signal_stop_entry_set_reconnecting(output: *mut c_void, value: bool);
    fn obs_output_signal_stop_entry_end_for_reconnect(output: *mut c_void);
    fn obs_output_signal_stop_entry_reconnect(output: *mut c_void, was_reconnecting: bool);
    fn obs_output_signal_stop_entry_clear_delay(output: *mut c_void);
    fn obs_output_signal_stop_entry_end_data_capture(output: *mut c_void);
}

/// The caller's output; NULL only before [`Output::valid`] refuses it.
struct Live(*mut c_void);

impl Output for Live {
    fn valid(&mut self, func: &'static CStr) -> bool {
        // SAFETY: the adapter only compares the pointer with NULL and logs.
        unsafe { obs_output_signal_stop_entry_valid(self.0, func.as_ptr()) }
    }
    fn set_stop_code(&mut self, code: i32) {
        // SAFETY: valid() passed, so the output is the caller's live one, and
        // its reason lives as long as it (#7884).
        match unsafe { crate::ffi::output_threads::stop_code(self.0) } {
            Some((reason, mut field)) => reason.store(&mut field, code),
            // SAFETY: as above; the adapter stores its stop code, as the C
            // did.
            None => unsafe { obs_output_signal_stop_entry_set_stop_code(self.0, code) },
        }
    }
    fn reconnect_retry_max(&mut self) -> i32 {
        // SAFETY: as in set_stop_code(); the adapter reads the setting.
        unsafe { obs_output_signal_stop_entry_retry_max(self.0) }
    }
    fn check_reconnect_cb(&mut self, code: i32) -> bool {
        // SAFETY: as in set_stop_code(); the adapter calls the output's own
        // callback, if any, with its own parameter.
        unsafe { obs_output_signal_stop_entry_check_reconnect_cb(self.0, code) }
    }
    fn reconnecting(&mut self) -> bool {
        // SAFETY: as in set_stop_code(); the adapter loads the atomic.
        unsafe { obs_output_signal_stop_entry_reconnecting(self.0) }
    }
    fn delay_active(&mut self) -> bool {
        // SAFETY: as in reconnecting().
        unsafe { obs_output_signal_stop_entry_delay_active(self.0) }
    }
    fn add_delay_restart_ref(&mut self) {
        // SAFETY: as in set_stop_code(); the adapter increments the atomic.
        unsafe { obs_output_signal_stop_entry_add_delay_restart_ref(self.0) }
    }
    fn set_reconnecting(&mut self, value: bool) {
        // SAFETY: as in set_stop_code(); the adapter stores the atomic.
        unsafe { obs_output_signal_stop_entry_set_reconnecting(self.0, value) }
    }
    fn reconnect_coming(&mut self) {
        // SAFETY: as in set_reconnecting(); the record lives as long as the
        // output.
        if let Some(answers) = unsafe { crate::ffi::output_threads::answers(self.0) } {
            answers.reconnect_coming();
        }
    }
    fn end_capture_for_reconnect(&mut self) {
        // SAFETY: as in set_stop_code(); the capture end is libobs's own.
        unsafe { obs_output_signal_stop_entry_end_for_reconnect(self.0) }
    }
    fn reconnect(&mut self, was_reconnecting: bool) {
        // SAFETY: as in set_stop_code(); the reconnect is libobs's own, with
        // its thread and locks.
        unsafe { obs_output_signal_stop_entry_reconnect(self.0, was_reconnecting) }
    }
    fn clear_delay(&mut self) {
        // SAFETY: as in set_reconnecting().
        unsafe { obs_output_signal_stop_entry_clear_delay(self.0) }
    }
    fn end_data_capture(&mut self) {
        // SAFETY: as in end_capture_for_reconnect().
        unsafe { obs_output_signal_stop_entry_end_data_capture(self.0) }
    }
}

/// `void obs_output_signal_stop(obs_output_t *output, int code)`.
///
/// # Safety
/// A non-NULL output is live, as the C requires.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_output_signal_stop(output: *mut c_void, code: c_int) {
    // SAFETY: the caller's.
    let _using = unsafe { super::output_threads::call(output) };
    signal_stop(&mut Live(output), code);
}
