//! `obs_output_end_data_capture()` (`EXPORT`, #6248) and the hidden
//! `obs_output_end_data_capture_with_signal()` that `obs_output_signal_stop()`
//! reaches for a reconnect, over the live adapter
//! `libobs/obs-output-end-data-capture-fields.c.h`, which keeps the NULL
//! check and its diagnostic, every atomic, the flags, the stop parameters and
//! the "stop" signal, the stopping event, the frame log, the joins, both
//! threads and the warning in C.
use super::output_threads::{self, EndThread};
use crate::output_end_data_capture::{Output, end_data_capture};
use crate::output_threads::EndStart;
use ::core::ffi::{CStr, c_char, c_int, c_long, c_void};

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
    fn obs_output_end_data_capture_entry_data_capture_ending(output: *const c_void) -> bool;
    fn obs_output_end_data_capture_entry_stop_params(output: *mut c_void, params: *mut Calldata);
    fn obs_output_end_data_capture_entry_join_end_thread(output: *mut c_void);
    fn obs_output_end_data_capture_entry_set_end_thread_active(output: *mut c_void, value: bool);
    fn obs_output_end_data_capture_entry_create_shutdown_thread(
        output: *mut c_void,
        thread: *mut EndThread,
    ) -> c_int;
    fn obs_output_end_data_capture_entry_signal_stop(output: *mut c_void, params: *mut Calldata);
    fn obs_output_end_data_capture_entry_reset_stop_code(output: *mut c_void);
    fn obs_output_end_data_capture_entry_signal_stopping(output: *mut c_void);
    fn obs_output_end_data_capture_entry_delay_active(output: *const c_void) -> bool;
    fn obs_output_end_data_capture_entry_clear_delay_capturing(output: *mut c_void);
    fn obs_output_end_data_capture_entry_delay_restart_refs(output: *mut c_void) -> c_long;
    fn obs_output_end_data_capture_entry_clear_delay_active(output: *mut c_void);
    fn obs_output_end_data_capture_entry_clear_data_active(output: *mut c_void) -> bool;
    fn obs_output_end_data_capture_entry_log_frame_info(output: *mut c_void);
    fn obs_output_end_data_capture_entry_create_end_thread(
        output: *mut c_void,
        thread: *mut EndThread,
    ) -> c_int;
    fn obs_output_end_data_capture_entry_warn_end_thread_failed(output: *mut c_void);
    fn obs_output_end_data_capture_entry_run_end_thread(output: *mut c_void);
}

/// The caller's output; NULL only before [`Output::valid`] refuses it.
struct Live {
    output: *mut c_void,
    /// While this caller may start an end thread and has not published it.
    start: Option<EndStart<EndThread>>,
    /// The thread it created.
    thread: EndThread,
}

impl Live {
    fn new(output: *mut c_void) -> Self {
        Self {
            output,
            start: None,
            thread: EndThread::NONE,
        }
    }
}

impl Output for Live {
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
        // SAFETY: as in active().
        let ending =
            || unsafe { obs_output_end_data_capture_entry_data_capture_ending(self.output) };
        // SAFETY: as in active().
        match unsafe { output_threads::end_threads(self.output) } {
            Some(threads) => {
                self.start = threads.claim_shutdown(ending);
                self.start.is_some()
            }
            None => !ending(),
        }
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
        // SAFETY: as in clear_starting(); the join is libobs's own.
        unsafe { obs_output_end_data_capture_entry_join_end_thread(self.output) }
    }
    fn set_end_thread_active(&mut self, value: bool) {
        // SAFETY: as in clear_starting().
        let mark = || unsafe {
            obs_output_end_data_capture_entry_set_end_thread_active(self.output, value);
        };
        match &self.start {
            Some(start) => start.mark_active(mark),
            None => mark(),
        }
        if !value {
            // The shutdown thread did not start.
            self.start = None;
        }
    }
    fn create_shutdown_thread(&mut self) -> i32 {
        // SAFETY: as in clear_starting(); the adapter starts libobs's own
        // thread on the output, which outlives it until joined.
        unsafe {
            obs_output_end_data_capture_entry_create_shutdown_thread(
                self.output,
                &raw mut self.thread,
            )
        }
    }
    fn set_end_thread_joinable(&mut self) {
        // SAFETY: as in clear_starting(); the thread is the one just created.
        unsafe { output_threads::publish_end_thread(self.output, self.start.take(), &self.thread) }
    }
    fn signal_stop(&mut self, mut params: Calldata) {
        // SAFETY: as in clear_starting(); the calldata is the one
        // stop_params() initialized (moved, as the C struct may be), and the
        // adapter frees it after the signal.
        unsafe { obs_output_end_data_capture_entry_signal_stop(self.output, &raw mut params) }
    }
    fn reset_stop_code(&mut self) {
        // SAFETY: as in clear_starting().
        unsafe { obs_output_end_data_capture_entry_reset_stop_code(self.output) }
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
        self.start =
            unsafe { output_threads::end_threads(self.output) }.and_then(|threads| threads.start());
        // SAFETY: as above.
        let cleared = unsafe { obs_output_end_data_capture_entry_clear_data_active(self.output) };
        if !cleared {
            self.start = None;
        }
        cleared
    }
    fn end_thread_refused(&mut self) -> bool {
        // SAFETY: as in clear_starting().
        self.start.is_none() && unsafe { output_threads::end_threads(self.output) }.is_some()
    }
    fn log_frame_info(&mut self) {
        // SAFETY: as in clear_starting(); the log is libobs's own.
        unsafe { obs_output_end_data_capture_entry_log_frame_info(self.output) }
    }
    fn create_end_thread(&mut self) -> i32 {
        // The thread, or run_end_thread() without one, takes this over.
        // SAFETY: as in clear_starting().
        unsafe { output_threads::announce_end_thread(self.output) };
        // SAFETY: as in create_shutdown_thread().
        unsafe {
            obs_output_end_data_capture_entry_create_end_thread(self.output, &raw mut self.thread)
        }
    }
    fn warn_end_thread_failed(&mut self) {
        // SAFETY: as in clear_starting(); the adapter logs the name.
        unsafe { obs_output_end_data_capture_entry_warn_end_thread_failed(self.output) }
    }
    fn run_end_thread(&mut self) {
        // No thread to publish, and a handler in here may destroy the output.
        self.start = None;
        // SAFETY: as in clear_starting(); the thread body is libobs's own.
        unsafe { obs_output_end_data_capture_entry_run_end_thread(self.output) }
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
    end_data_capture(&mut Live::new(output), true);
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
    end_data_capture(&mut Live::new(output), signal);
}
