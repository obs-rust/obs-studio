//! `obs_output_pause()` (`EXPORT`, #6236) over the live adapter
//! `libobs/obs-output-pause-entry-fields.c.h`, which keeps the NULL check and
//! its diagnostic, the flags read, the `active` and `paused` loads, the
//! encoder and raw pause, the `paused` store, the signal and the log line in
//! C.
use crate::output_pause_entry::{Output, pause};
use ::core::ffi::{CStr, c_char, c_void};

unsafe extern "C" {
    fn obs_output_pause_entry_valid(output: *const c_void, func: *const c_char) -> bool;
    fn obs_output_pause_entry_flags(output: *const c_void) -> u32;
    fn obs_output_pause_entry_active(output: *const c_void) -> bool;
    fn obs_output_pause_entry_paused(output: *const c_void) -> bool;
    fn obs_output_pause_entry_encoded(output: *const c_void) -> bool;
    fn obs_output_pause_entry_encoded_pause(output: *mut c_void, pause: bool) -> bool;
    fn obs_output_pause_entry_raw_pause(output: *mut c_void, pause: bool) -> bool;
    fn obs_output_pause_entry_set_paused(output: *mut c_void, pause: bool);
    fn obs_output_pause_entry_signal(output: *mut c_void, signal: *const c_char);
    fn obs_output_pause_entry_log(output: *const c_void, prefix: *const c_char);
}

/// The caller's output; NULL only before [`Output::valid`] refuses it.
struct Live(*mut c_void);

impl Output for Live {
    fn valid(&mut self, func: &'static CStr) -> bool {
        // SAFETY: the adapter only compares the pointer with NULL and logs.
        unsafe { obs_output_pause_entry_valid(self.0, func.as_ptr()) }
    }
    fn flags(&mut self) -> u32 {
        // SAFETY: valid() passed, so the output is the caller's live one;
        // the adapter reads its flags.
        unsafe { obs_output_pause_entry_flags(self.0) }
    }
    fn active(&mut self) -> bool {
        // SAFETY: as in flags(); the adapter loads the atomic.
        unsafe { obs_output_pause_entry_active(self.0) }
    }
    fn paused(&mut self) -> bool {
        // SAFETY: as in active().
        unsafe { obs_output_pause_entry_paused(self.0) }
    }
    fn encoded(&mut self) -> bool {
        // SAFETY: as in flags().
        unsafe { obs_output_pause_entry_encoded(self.0) }
    }
    fn encoded_pause(&mut self, pause: bool) -> bool {
        // SAFETY: as in flags(); the adapter runs libobs's own encoder
        // pause, with its locks.
        unsafe { obs_output_pause_entry_encoded_pause(self.0, pause) }
    }
    fn raw_pause(&mut self, pause: bool) -> bool {
        // SAFETY: as in encoded_pause().
        unsafe { obs_output_pause_entry_raw_pause(self.0, pause) }
    }
    fn set_paused(&mut self, pause: bool) {
        // SAFETY: as in active(); the adapter stores the atomic.
        unsafe { obs_output_pause_entry_set_paused(self.0, pause) }
    }
    fn signal(&mut self, signal: &'static CStr) {
        // SAFETY: as in flags(); the adapter signals the output's own
        // handler, as the C did.
        unsafe { obs_output_pause_entry_signal(self.0, signal.as_ptr()) }
    }
    fn log_paused(&mut self, prefix: &'static CStr) {
        // SAFETY: as in flags(); the adapter logs the output's name.
        unsafe { obs_output_pause_entry_log(self.0, prefix.as_ptr()) }
    }
}

/// `bool obs_output_pause(obs_output_t *output, bool pause)`.
///
/// # Safety
/// A non-NULL output is live, as the C requires.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_output_pause(output: *mut c_void, pause_: bool) -> bool {
    // SAFETY: the caller's.
    let _using = unsafe { super::output_threads::call(output) };
    pause(&mut Live(output), pause_)
}
