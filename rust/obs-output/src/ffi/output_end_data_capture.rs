//! `obs_output_end_data_capture()` (`EXPORT`, #6248) and the hidden
//! `obs_output_end_data_capture_with_signal()` that `obs_output_signal_stop()`
//! reaches for a reconnect, over the live adapter
//! `libobs/obs-output-end-data-capture-fields.c.h`, which keeps the NULL
//! check and its diagnostic, the other atomics, the flags, the stop parameters
//! and the "stop" signal, the stopping event, the frame log and the warning in
//! C. The threads are [`super::output_threads`]'s.
use super::output_threads::{self, Owned};
use crate::output_end_data_capture::{EndThreadStart, Output, end_data_capture};
use ::core::ffi::{CStr, c_char, c_long, c_void};

/// `struct calldata` of the public `callback/calldata.h`: the stop
/// parameters, held here between their copy and the "stop" signal, as the
/// C held them on its stack.
#[repr(C)]
pub struct Calldata {
    stack: *mut u8,
    size: usize,
    capacity: usize,
    fixed: bool,
}

impl Calldata {
    /// `struct calldata params = {0}`.
    pub(crate) const fn zeroed() -> Self {
        Self {
            stack: ::core::ptr::null_mut(),
            size: 0,
            capacity: 0,
            fixed: false,
        }
    }
}

unsafe extern "C" {
    fn obs_output_end_data_capture_entry_valid(output: *const c_void, func: *const c_char) -> bool;
    fn obs_output_end_data_capture_entry_clear_starting(output: *mut c_void);
    fn obs_output_end_data_capture_entry_active(output: *const c_void) -> bool;
    fn obs_output_end_data_capture_entry_data_active(output: *mut c_void) -> bool;
    fn obs_output_end_data_capture_entry_flags(output: *const c_void) -> u32;
    fn obs_output_end_data_capture_entry_stop_params(output: *mut c_void, params: *mut Calldata);
    fn obs_output_end_data_capture_entry_signal_stop(output: *mut c_void, params: *mut Calldata);
    fn obs_output_end_data_capture_entry_reset_stop_code(output: *mut c_void);
    fn obs_output_end_data_capture_entry_signal_stopping(output: *mut c_void);
    fn obs_output_end_data_capture_entry_delay_active(output: *const c_void) -> bool;
    fn obs_output_end_data_capture_entry_clear_delay_capturing(output: *mut c_void);
    fn obs_output_end_data_capture_entry_delay_restart_refs(output: *mut c_void) -> c_long;
    fn obs_output_end_data_capture_entry_clear_delay_active(output: *mut c_void);
    fn obs_output_end_data_capture_entry_clear_data_active(output: *mut c_void) -> bool;
    fn obs_output_end_data_capture_entry_log_frame_info(output: *mut c_void);
    fn obs_output_end_data_capture_entry_warn_end_thread_failed(output: *mut c_void);
}

/// The end-capture threads, for one end of an output's capture. Tier 3 records
/// each step of the C with one of its own; libobs has [`Owned`].
///
/// # Safety
/// Every method is called on a live output, and the callers keep the order of
/// [`Output`]'s methods.
#[allow(clippy::missing_safety_doc)]
pub trait EndCaptureThreads {
    /// The caller is about to clear `data_active`, and may start a thread.
    unsafe fn may_start(&mut self, output: *mut c_void);
    /// Another caller cleared `data_active`.
    fn starts_none(&mut self);
    /// [`Output::claim_shutdown`].
    unsafe fn claim_shutdown(&mut self, output: *mut c_void) -> bool;
    /// [`Output::join_end_thread`].
    unsafe fn join(&mut self, output: *mut c_void);
    /// [`Output::start_shutdown_thread`].
    unsafe fn start_shutdown(&mut self, output: *mut c_void);
    /// [`Output::start_end_thread`].
    unsafe fn start_end(&mut self, output: *mut c_void) -> EndThreadStart;
    /// [`Output::run_end_thread`].
    unsafe fn run_end(&mut self, output: *mut c_void);
}

/// The caller's output; NULL only before [`Output::valid`] refuses it.
struct Live<T> {
    output: *mut c_void,
    threads: T,
}

impl<T: EndCaptureThreads> Output for Live<T> {
    type Params = Calldata;

    fn valid(&mut self, func: &'static CStr) -> bool {
        // SAFETY: the adapter only compares the pointer with NULL and logs.
        unsafe { obs_output_end_data_capture_entry_valid(self.output, func.as_ptr()) }
    }
    fn clear_starting(&mut self) {
        // SAFETY: valid() passed, so the output is the caller's live one;
        // the adapter stores the atomic.
        unsafe { obs_output_end_data_capture_entry_clear_starting(self.output) }
    }
    fn active(&mut self) -> bool {
        // SAFETY: as in clear_starting(); the adapter loads the atomic.
        unsafe { obs_output_end_data_capture_entry_active(self.output) }
    }
    fn data_active(&mut self) -> bool {
        // SAFETY: as in active().
        unsafe { obs_output_end_data_capture_entry_data_active(self.output) }
    }
    fn flags(&mut self) -> u32 {
        // SAFETY: as in clear_starting(); the adapter reads info.flags.
        unsafe { obs_output_end_data_capture_entry_flags(self.output) }
    }
    fn claim_shutdown(&mut self) -> bool {
        // SAFETY: as in clear_starting().
        unsafe { self.threads.claim_shutdown(self.output) }
    }
    fn claim_answer(&mut self) -> bool {
        // SAFETY: as in clear_starting().
        unsafe { output_threads::answers(self.output) }.is_none_or(|a| a.by_plugin())
    }
    fn stop_params(&mut self) -> Calldata {
        let mut params = Calldata::zeroed();
        // SAFETY: as in clear_starting(); the adapter initializes the
        // calldata, which signal_stop() frees.
        unsafe { obs_output_end_data_capture_entry_stop_params(self.output, &raw mut params) };
        params
    }
    fn join_end_thread(&mut self) {
        // SAFETY: as in clear_starting().
        unsafe { self.threads.join(self.output) }
    }
    fn start_shutdown_thread(&mut self) {
        // SAFETY: as in clear_starting().
        unsafe { self.threads.start_shutdown(self.output) }
    }
    fn signal_stop(&mut self, mut params: Calldata) {
        // SAFETY: as in clear_starting(); the calldata is the one
        // stop_params() initialized (moved, as the C struct may be), and the
        // adapter frees it after the signal.
        unsafe { obs_output_end_data_capture_entry_signal_stop(self.output, &raw mut params) }
    }
    fn reset_stop_code(&mut self) {
        // SAFETY: as in clear_starting(). The "stop" took its reason and reset
        // the field with the parameters (#7884): a reset here would drop an
        // error stored since.
        if unsafe { output_threads::stop_code(self.output) }.is_none() {
            // SAFETY: as in clear_starting().
            unsafe { obs_output_end_data_capture_entry_reset_stop_code(self.output) }
        }
    }
    fn signal_stopping(&mut self) {
        // SAFETY: as in clear_starting(); the event is the output's own.
        unsafe { obs_output_end_data_capture_entry_signal_stopping(self.output) }
    }
    fn delay_active(&mut self) -> bool {
        // SAFETY: as in active().
        unsafe { obs_output_end_data_capture_entry_delay_active(self.output) }
    }
    fn clear_delay_capturing(&mut self) {
        // SAFETY: as in clear_starting().
        unsafe { obs_output_end_data_capture_entry_clear_delay_capturing(self.output) }
    }
    // `long` is `i64` on Linux and macOS and `i32` on Windows.
    #[allow(clippy::useless_conversion)]
    fn delay_restart_refs(&mut self) -> i64 {
        // SAFETY: as in active().
        i64::from(unsafe { obs_output_end_data_capture_entry_delay_restart_refs(self.output) })
    }
    fn clear_delay_active(&mut self) {
        // SAFETY: as in clear_starting().
        unsafe { obs_output_end_data_capture_entry_clear_delay_active(self.output) }
    }
    fn clear_data_active(&mut self) -> bool {
        // SAFETY: as in clear_starting().
        unsafe {
            self.threads.may_start(self.output);
            let cleared = obs_output_end_data_capture_entry_clear_data_active(self.output);
            if !cleared {
                self.threads.starts_none();
            }
            cleared
        }
    }
    fn log_frame_info(&mut self) {
        // SAFETY: as in clear_starting(); the log is libobs's own.
        unsafe { obs_output_end_data_capture_entry_log_frame_info(self.output) }
    }
    fn start_end_thread(&mut self) -> EndThreadStart {
        // SAFETY: as in clear_starting().
        unsafe { self.threads.start_end(self.output) }
    }
    fn warn_end_thread_failed(&mut self) {
        // SAFETY: as in clear_starting(); the adapter logs the name.
        unsafe { obs_output_end_data_capture_entry_warn_end_thread_failed(self.output) }
    }
    fn run_end_thread(&mut self) {
        // SAFETY: as in clear_starting().
        unsafe { self.threads.run_end(self.output) }
    }
}

/// `void obs_output_end_data_capture(obs_output_t *output)`.
///
/// # Safety
/// A non-NULL output is live, as the C requires.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_output_end_data_capture(output: *mut c_void) {
    // SAFETY: the caller's.
    let _using = unsafe { output_threads::call(output) };
    // SAFETY: the caller's.
    unsafe { end_data_capture_with(output, true, Owned::default()) };
}

/// `obs_output_end_data_capture_internal(output, signal)`, for
/// `obs_output_signal_stop()`'s reconnect (hidden from libobs's ABI).
///
/// # Safety
/// As [`obs_output_end_data_capture`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_output_end_data_capture_with_signal(
    output: *mut c_void,
    signal: bool,
) {
    // SAFETY: the caller's.
    let _using = unsafe { output_threads::call(output) };
    // SAFETY: the caller's.
    unsafe { end_data_capture_with(output, signal, Owned::default()) };
}

/// The end of a capture, with `threads` as the output's threads.
///
/// # Safety
/// As [`obs_output_end_data_capture`].
pub unsafe fn end_data_capture_with(
    output: *mut c_void,
    signal: bool,
    threads: impl EndCaptureThreads,
) {
    end_data_capture(&mut Live { output, threads }, signal);
}
