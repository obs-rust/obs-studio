//! `obs_output_start()` (`EXPORT`, #6242) over the live adapter
//! `libobs/obs-output-start-entry-fields.c.h`, which keeps the NULL check
//! and its diagnostic, the plugin data, flags and delay reads, the
//! `starting` and `delay_active` loads, the "already starting" warning, the
//! service, the checked delayed and actual starts, the reset lock entries
//! and the "starting" signal in C.
use crate::output_start_entry::{Output, start};
use ::core::ffi::{CStr, c_char, c_void};

unsafe extern "C" {
    fn obs_output_start_entry_valid(output: *const c_void, func: *const c_char) -> bool;
    fn obs_output_start_entry_has_data(output: *const c_void) -> bool;
    fn obs_output_start_entry_reset_lock();
    fn obs_output_start_entry_reset_unlock();
    fn obs_output_start_entry_starting(output: *const c_void) -> bool;
    fn obs_output_start_entry_delay_active(output: *const c_void) -> bool;
    fn obs_output_start_entry_warn_already_starting(output: *const c_void);
    fn obs_output_start_entry_flags(output: *const c_void) -> u32;
    fn obs_output_start_entry_service_can_try_to_connect(output: *const c_void) -> bool;
    fn obs_output_start_entry_service_initialize(output: *mut c_void) -> bool;
    fn obs_output_start_entry_delay_sec(output: *const c_void) -> u32;
    fn obs_output_start_entry_delay_start(output: *mut c_void) -> bool;
    fn obs_output_start_entry_actual(output: *mut c_void) -> bool;
    fn obs_output_start_entry_signal(output: *mut c_void);
}

/// The caller's output; NULL only before [`Output::valid`] refuses it.
struct Live(*mut c_void);

impl Output for Live {
    fn valid(&mut self, func: &'static CStr) -> bool {
        // SAFETY: the adapter only compares the pointer with NULL and logs.
        unsafe { obs_output_start_entry_valid(self.0, func.as_ptr()) }
    }
    fn has_data(&mut self) -> bool {
        // SAFETY: valid() passed, so the output is the caller's live one;
        // the adapter reads its plugin data pointer.
        unsafe { obs_output_start_entry_has_data(self.0) }
    }
    fn reset_lock(&mut self) {
        // SAFETY: the adapter takes libobs's recursive video reset lock;
        // it holds no output-specific state.
        unsafe { obs_output_start_entry_reset_lock() }
    }
    fn reset_unlock(&mut self) {
        // SAFETY: balances reset_lock() on every path after it is taken.
        unsafe { obs_output_start_entry_reset_unlock() }
    }
    fn starting(&mut self) -> bool {
        // SAFETY: as in has_data(); the adapter loads the atomic.
        unsafe { obs_output_start_entry_starting(self.0) }
    }
    fn delay_active(&mut self) -> bool {
        // SAFETY: as in starting().
        unsafe { obs_output_start_entry_delay_active(self.0) }
    }
    fn warn_already_starting(&mut self) {
        // SAFETY: as in has_data(); the adapter logs the output's name.
        unsafe { obs_output_start_entry_warn_already_starting(self.0) }
    }
    fn flags(&mut self) -> u32 {
        // SAFETY: as in has_data().
        unsafe { obs_output_start_entry_flags(self.0) }
    }
    fn service_can_try_to_connect(&mut self) -> bool {
        // SAFETY: as in has_data(); the adapter passes the output's
        // service, NULL or not, to libobs's own check.
        unsafe { obs_output_start_entry_service_can_try_to_connect(self.0) }
    }
    fn service_initialize(&mut self) -> bool {
        // SAFETY: as in service_can_try_to_connect(), which passed, so the
        // service is not NULL.
        unsafe { obs_output_start_entry_service_initialize(self.0) }
    }
    fn delay_sec(&mut self) -> u32 {
        // SAFETY: as in has_data().
        unsafe { obs_output_start_entry_delay_sec(self.0) }
    }
    fn delay_start(&mut self) -> bool {
        // SAFETY: as in has_data(); the checked delayed start borrows the
        // reset lock and restores it before returning.
        unsafe { obs_output_start_entry_delay_start(self.0) }
    }
    fn actual_start(&mut self) -> bool {
        // SAFETY: as in has_data(); the start is libobs's own.
        unsafe { obs_output_start_entry_actual(self.0) }
    }
    fn signal_starting(&mut self) {
        // SAFETY: as in has_data(); the adapter signals the output's own
        // handler, as the C did.
        unsafe { obs_output_start_entry_signal(self.0) }
    }
}

/// `bool obs_output_start(obs_output_t *output)`.
///
/// # Safety
/// A non-NULL output is live, as the C requires.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_output_start(output: *mut c_void) -> bool {
    // SAFETY: the caller's.
    let _using = unsafe { super::output_threads::call(output) };
    start(&mut Live(output))
}
