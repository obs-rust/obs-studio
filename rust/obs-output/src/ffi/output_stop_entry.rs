//! `obs_output_stop()` (`EXPORT`, #6239) over the live adapter
//! `libobs/obs-output-stop-entry-fields.c.h`, which keeps the NULL check and
//! its diagnostic, the plugin data, flags and delay reads, the `active` and
//! `reconnecting` loads, the stopping event, the forced and delayed stops,
//! the "stopping" signal, the clock and the stop itself in C.
use crate::output_stop_entry::{Output, stop};
use ::core::ffi::{CStr, c_char, c_void};

unsafe extern "C" {
    fn obs_output_stop_entry_valid(output: *const c_void, func: *const c_char) -> bool;
    fn obs_output_stop_entry_has_data(output: *const c_void) -> bool;
    fn obs_output_stop_entry_active(output: *const c_void) -> bool;
    fn obs_output_stop_entry_reconnecting(output: *const c_void) -> bool;
    fn obs_output_stop_entry_force_stop(output: *mut c_void);
    fn obs_output_stop_entry_flags(output: *const c_void) -> u32;
    fn obs_output_stop_entry_active_delay_ns(output: *const c_void) -> u64;
    fn obs_output_stop_entry_delay_stop(output: *mut c_void);
    fn obs_output_stop_entry_stopping(output: *const c_void) -> bool;
    fn obs_output_stop_entry_signal(output: *mut c_void);
    fn obs_output_stop_entry_now() -> u64;
    fn obs_output_stop_entry_actual(output: *mut c_void, force: bool, ts: u64);
}

/// The caller's output; NULL only before [`Output::valid`] refuses it.
struct Live(*mut c_void);

impl Output for Live {
    fn valid(&mut self, func: &'static CStr) -> bool {
        // SAFETY: the adapter only compares the pointer with NULL and logs.
        unsafe { obs_output_stop_entry_valid(self.0, func.as_ptr()) }
    }
    fn has_data(&mut self) -> bool {
        // SAFETY: valid() passed, so the output is the caller's live one;
        // the adapter reads its plugin data pointer.
        unsafe { obs_output_stop_entry_has_data(self.0) }
    }
    fn active(&mut self) -> bool {
        // SAFETY: as in has_data(); the adapter loads the atomic.
        unsafe { obs_output_stop_entry_active(self.0) }
    }
    fn reconnecting(&mut self) -> bool {
        // SAFETY: as in active().
        unsafe { obs_output_stop_entry_reconnecting(self.0) }
    }
    fn stop_before_reconnect(&mut self) -> bool {
        // SAFETY: as in has_data().
        unsafe { crate::ffi::output_threads::answers(self.0) }
            .is_some_and(crate::output_threads::Answers::stop_before_reconnect)
    }
    fn force_stop(&mut self) {
        // SAFETY: as in has_data(); the forced stop is libobs's own.
        unsafe { obs_output_stop_entry_force_stop(self.0) }
    }
    fn flags(&mut self) -> u32 {
        // SAFETY: as in has_data().
        unsafe { obs_output_stop_entry_flags(self.0) }
    }
    fn active_delay_ns(&mut self) -> u64 {
        // SAFETY: as in has_data().
        unsafe { obs_output_stop_entry_active_delay_ns(self.0) }
    }
    fn delay_stop(&mut self) {
        // SAFETY: as in has_data(); the delayed stop is libobs's own, with
        // its locks.
        unsafe { obs_output_stop_entry_delay_stop(self.0) }
    }
    fn stopping(&mut self) -> bool {
        // SAFETY: as in has_data(); the adapter tries the stopping event.
        unsafe { obs_output_stop_entry_stopping(self.0) }
    }
    fn signal_stopping(&mut self) {
        // SAFETY: as in has_data(); the adapter signals the output's own
        // handler, as the C did.
        unsafe { obs_output_stop_entry_signal(self.0) }
    }
    fn now(&mut self) -> u64 {
        // SAFETY: reads the clock.
        unsafe { obs_output_stop_entry_now() }
    }
    fn actual_stop(&mut self, force: bool, ts: u64) {
        // SAFETY: as in has_data(); the stop is libobs's own.
        unsafe { obs_output_stop_entry_actual(self.0, force, ts) }
    }
}

/// `void obs_output_stop(obs_output_t *output)`.
///
/// # Safety
/// A non-NULL output is live, as the C requires.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_output_stop(output: *mut c_void) {
    // SAFETY: the caller's.
    let _using = unsafe { super::output_threads::call(output) };
    stop(&mut Live(output));
}
