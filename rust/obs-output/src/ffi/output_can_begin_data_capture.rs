//! `obs_output_can_begin_data_capture()` (`EXPORT`, #6231) over the live
//! adapter `libobs/obs-output-can-begin-data-capture-fields.c.h`, which keeps
//! the NULL check and its diagnostic, the `delay_active` and `active` loads,
//! the end-capture join and `can_begin_data_capture()` in C.
use crate::output_can_begin_data_capture::{Output, can_begin_data_capture};
use ::core::ffi::{CStr, c_char, c_void};

unsafe extern "C" {
    fn obs_output_can_begin_data_capture_valid(output: *const c_void, func: *const c_char) -> bool;
    fn obs_output_can_begin_data_capture_delay_active(output: *const c_void) -> bool;
    fn obs_output_can_begin_data_capture_active(output: *const c_void) -> bool;
    fn obs_output_can_begin_data_capture_join(output: *const c_void);
    fn obs_output_can_begin_data_capture_ready(output: *const c_void) -> bool;
}

/// The caller's output; NULL only before [`Output::valid`] refuses it.
struct Live(*const c_void);

impl Output for Live {
    fn valid(&mut self, func: &'static CStr) -> bool {
        // SAFETY: the adapter only compares the pointer with NULL and logs.
        unsafe { obs_output_can_begin_data_capture_valid(self.0, func.as_ptr()) }
    }
    fn delay_active(&mut self) -> bool {
        // SAFETY: valid() passed, so the output is the caller's live one;
        // the adapter loads its atomic.
        unsafe { obs_output_can_begin_data_capture_delay_active(self.0) }
    }
    fn active(&mut self) -> bool {
        // SAFETY: as in delay_active().
        unsafe { obs_output_can_begin_data_capture_active(self.0) }
    }
    fn join_end_data_capture_thread(&mut self) {
        // SAFETY: as in delay_active(); the adapter joins the output's own
        // end-capture thread, as the C did.
        unsafe { obs_output_can_begin_data_capture_join(self.0) }
    }
    fn ready(&mut self) -> bool {
        // SAFETY: as in delay_active(); the adapter only reads the output.
        unsafe { obs_output_can_begin_data_capture_ready(self.0) }
    }
}

/// `bool obs_output_can_begin_data_capture(const obs_output_t *output,
/// uint32_t flags)`.
///
/// # Safety
/// A non-NULL output is live, as the C requires.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_output_can_begin_data_capture(
    output: *const c_void,
    flags: u32,
) -> bool {
    can_begin_data_capture(&mut Live(output), flags)
}
