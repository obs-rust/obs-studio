//! `obs_output_begin_data_capture()` (`EXPORT`, #6261) over the live adapter
//! `libobs/obs-output-begin-data-capture-fields.c.h`, which keeps the NULL
//! check and its diagnostic, every atomic, the flags, the delayed capture,
//! the raw reset, the capture check, the pairing, the hook, the batch size,
//! the service activation and the signals in C.
use crate::output_begin_data_capture::{Output, begin_data_capture};
use ::core::ffi::{CStr, c_char, c_void};

unsafe extern "C" {
    fn obs_output_begin_data_capture_entry_valid(
        output: *const c_void,
        func: *const c_char,
    ) -> bool;
    fn obs_output_begin_data_capture_entry_delay_active(output: *const c_void) -> bool;
    fn obs_output_begin_data_capture_entry_begin_delayed(output: *mut c_void) -> bool;
    fn obs_output_begin_data_capture_entry_active(output: *const c_void) -> bool;
    fn obs_output_begin_data_capture_entry_clear_total_frames(output: *mut c_void);
    fn obs_output_begin_data_capture_entry_clear_delivered_packet(output: *mut c_void);
    fn obs_output_begin_data_capture_entry_flags(output: *const c_void) -> u32;
    fn obs_output_begin_data_capture_entry_reset_raw(output: *mut c_void);
    fn obs_output_begin_data_capture_entry_can_begin(output: *const c_void) -> bool;
    fn obs_output_begin_data_capture_entry_pair(output: *mut c_void);
    fn obs_output_begin_data_capture_entry_set_data_active(output: *mut c_void);
    fn obs_output_begin_data_capture_entry_hook(output: *mut c_void);
    fn obs_output_begin_data_capture_entry_batch_size(output: *mut c_void);
    fn obs_output_begin_data_capture_entry_activate_service(output: *mut c_void);
    fn obs_output_begin_data_capture_entry_signal_activate(output: *mut c_void);
    fn obs_output_begin_data_capture_entry_set_active(output: *mut c_void);
    fn obs_output_begin_data_capture_entry_reconnecting(output: *const c_void) -> bool;
    fn obs_output_begin_data_capture_entry_signal_reconnect_success(output: *mut c_void);
    fn obs_output_begin_data_capture_entry_clear_reconnecting(output: *mut c_void);
    fn obs_output_begin_data_capture_entry_signal_starting(output: *mut c_void);
    fn obs_output_begin_data_capture_entry_signal_start(output: *mut c_void);
    fn obs_output_begin_data_capture_entry_clear_starting(output: *mut c_void);
}

/// The caller's output; NULL only before [`Output::valid`] refuses it.
struct Live(*mut c_void);

impl Output for Live {
    fn valid(&mut self, func: &'static CStr) -> bool {
        // SAFETY: the adapter only compares the pointer with NULL and logs.
        unsafe { obs_output_begin_data_capture_entry_valid(self.0, func.as_ptr()) }
    }
    fn delay_active(&mut self) -> bool {
        // SAFETY: valid() passed, so the output is the caller's live one;
        // the adapter loads the atomic.
        unsafe { obs_output_begin_data_capture_entry_delay_active(self.0) }
    }
    fn begin_delayed_capture(&mut self) -> bool {
        // SAFETY: as in delay_active(); the delayed capture is libobs's own,
        // with its lock and signals.
        unsafe { obs_output_begin_data_capture_entry_begin_delayed(self.0) }
    }
    fn active(&mut self) -> bool {
        // SAFETY: as in delay_active().
        unsafe { obs_output_begin_data_capture_entry_active(self.0) }
    }
    fn clear_total_frames(&mut self) {
        // SAFETY: as in delay_active(); the adapter stores the atomic.
        unsafe { obs_output_begin_data_capture_entry_clear_total_frames(self.0) }
    }
    fn clear_delivered_packet(&mut self) {
        // SAFETY: as in clear_total_frames().
        unsafe { obs_output_begin_data_capture_entry_clear_delivered_packet(self.0) }
    }
    fn flags(&mut self) -> u32 {
        // SAFETY: as in delay_active().
        unsafe { obs_output_begin_data_capture_entry_flags(self.0) }
    }
    fn reset_raw_output(&mut self) {
        // SAFETY: as in delay_active(); the reset is libobs's own.
        unsafe { obs_output_begin_data_capture_entry_reset_raw(self.0) }
    }
    fn can_begin_data_capture(&mut self) -> bool {
        // SAFETY: as in delay_active(); the check is libobs's own.
        unsafe { obs_output_begin_data_capture_entry_can_begin(self.0) }
    }
    fn pair_encoders(&mut self) {
        // SAFETY: as in delay_active(); the pairing is libobs's own, with
        // its encoder locks.
        unsafe { obs_output_begin_data_capture_entry_pair(self.0) }
    }
    fn set_data_active(&mut self) {
        // SAFETY: as in clear_total_frames().
        unsafe { obs_output_begin_data_capture_entry_set_data_active(self.0) }
    }
    fn hook_data_capture(&mut self) {
        // SAFETY: as in delay_active(); the hook is libobs's own.
        unsafe { obs_output_begin_data_capture_entry_hook(self.0) }
    }
    fn calculate_batch_size(&mut self) {
        // SAFETY: as in delay_active(); the calculation is libobs's own.
        unsafe { obs_output_begin_data_capture_entry_batch_size(self.0) }
    }
    fn activate_service(&mut self) {
        // SAFETY: as in delay_active(); the adapter passes the output's
        // service to libobs's own activation, as the C did.
        unsafe { obs_output_begin_data_capture_entry_activate_service(self.0) }
    }
    fn signal_activate(&mut self) {
        // SAFETY: as in delay_active(); the adapter signals the output's
        // own handler.
        unsafe { obs_output_begin_data_capture_entry_signal_activate(self.0) }
    }
    fn set_active(&mut self) {
        // SAFETY: as in clear_total_frames().
        unsafe { obs_output_begin_data_capture_entry_set_active(self.0) }
    }
    fn reconnecting(&mut self) -> bool {
        // SAFETY: as in delay_active().
        unsafe { obs_output_begin_data_capture_entry_reconnecting(self.0) }
    }
    fn signal_reconnect_success(&mut self) {
        // SAFETY: as in signal_activate().
        unsafe { obs_output_begin_data_capture_entry_signal_reconnect_success(self.0) }
    }
    fn clear_reconnecting(&mut self) {
        // SAFETY: as in clear_total_frames().
        unsafe { obs_output_begin_data_capture_entry_clear_reconnecting(self.0) }
    }
    fn signal_starting(&mut self) {
        // SAFETY: as in signal_activate().
        unsafe { obs_output_begin_data_capture_entry_signal_starting(self.0) }
    }
    fn signal_start(&mut self) {
        // SAFETY: as in signal_activate().
        unsafe { obs_output_begin_data_capture_entry_signal_start(self.0) }
    }
    fn clear_starting(&mut self) {
        // SAFETY: as in clear_total_frames().
        unsafe { obs_output_begin_data_capture_entry_clear_starting(self.0) }
    }
}

/// `bool obs_output_begin_data_capture(obs_output_t *output, uint32_t flags)`;
/// the flags are unused, as in the C.
///
/// # Safety
/// A non-NULL output is live, as the C requires.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_output_begin_data_capture(output: *mut c_void, flags: u32) -> bool {
    let _ = flags;
    // SAFETY: the caller's.
    let _using = unsafe { super::output_threads::call(output) };
    begin_data_capture(&mut Live(output))
}
