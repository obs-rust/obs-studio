//! `obs_output_force_stop()` (`EXPORT`, #6221) over the live adapter
//! `libobs/obs-output-force-stop-fields.c.h`, which keeps the NULL check and
//! its diagnostic, the stopping event, the stop code, the "stopping" signal
//! and the stop itself in C.
use crate::output_force_stop::{Output, force_stop};
use ::core::ffi::{CStr, c_char, c_void};

unsafe extern "C" {
    fn obs_output_force_stop_valid(output: *const c_void, func: *const c_char) -> bool;
    fn obs_output_force_stop_stopping(output: *const c_void) -> bool;
    fn obs_output_force_stop_clear_code(output: *mut c_void);
    fn obs_output_force_stop_signal(output: *mut c_void);
    fn obs_output_force_stop_actual(output: *mut c_void, force: bool, ts: u64);
}

/// The caller's output; NULL only before [`Output::valid`] refuses it.
struct Live(*mut c_void);

impl Output for Live {
    fn valid(&mut self, func: &'static CStr) -> bool {
        // SAFETY: the adapter only compares the pointer with NULL and logs.
        unsafe { obs_output_force_stop_valid(self.0, func.as_ptr()) }
    }
    fn stopping(&mut self) -> bool {
        // SAFETY: valid() passed, so the output is the caller's live one;
        // the adapter tries its stopping event.
        unsafe { obs_output_force_stop_stopping(self.0) }
    }
    fn clear_stop_code(&mut self) {
        // SAFETY: as in stopping(); the reason lives as long as the output.
        // An error that waits for its "stop" stays (#7884).
        match unsafe { crate::ffi::output_threads::stop_code(self.0) } {
            Some((code, mut field)) => code.clear(&mut field),
            // SAFETY: as in stopping().
            None => unsafe { obs_output_force_stop_clear_code(self.0) },
        }
    }
    fn signal_stopping(&mut self) {
        // SAFETY: as in stopping(); the adapter signals the output's own
        // handler, as the C did.
        unsafe { obs_output_force_stop_signal(self.0) }
    }
    fn actual_stop(&mut self, force: bool, ts: u64) {
        // SAFETY: as in stopping(); the stop is libobs's own.
        unsafe { obs_output_force_stop_actual(self.0, force, ts) }
    }
}

/// `void obs_output_force_stop(obs_output_t *output)`.
///
/// # Safety
/// A non-NULL output is live, as the C requires.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_output_force_stop(output: *mut c_void) {
    // SAFETY: the caller's.
    let _using = unsafe { super::output_threads::call(output) };
    force_stop(&mut Live(output));
}
