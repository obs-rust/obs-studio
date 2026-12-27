//! `stop_params_init()`, `signal_stop_params()` and `signal_stop()` (hidden,
//! #6825) over the real private C steps: the last error's copy, the calldata,
//! the stop code and the "stop" signal, each behind a private adapter of the
//! live `libobs/obs-output-stop-signal-fields.c.h`. libobs reaches them as
//! `obs_output_stop_params_init()`, `obs_output_signal_stop_params()` and
//! `obs_output_stop_signal()`, through that file's inline forwarders, which
//! `obs_output_actual_stop()`, `obs_output_end_data_capture_internal()` and
//! `end_data_capture_thread()` call. The order is the safe core's
//! ([`crate::output_stop_signal`]).
pub use super::output_end_data_capture::Calldata;
use crate::output_stop_signal::{
    StopSignalFields, signal_stop, signal_stop_params, stop_params_init,
};
use core::ffi::{c_char, c_int, c_longlong, c_void};

/// `struct obs_output`, opaque here.
type Output = c_void;

unsafe extern "C" {
    fn obs_output_stop_signal_dup_last_error(output: *mut Output) -> *mut c_char;
    fn obs_output_stop_signal_init(params: *mut Calldata);
    fn obs_output_stop_signal_set_last_error(params: *mut Calldata, last_error: *const c_char);
    fn obs_output_stop_signal_free_last_error(last_error: *mut c_char);
    pub(super) fn obs_output_stop_signal_stop_code(output: *const Output) -> c_int;
    fn obs_output_stop_signal_set_code(params: *mut Calldata, code: c_longlong);
    fn obs_output_stop_signal_set_output(output: *mut Output, params: *mut Calldata);
    fn obs_output_stop_signal_send(output: *mut Output, params: *mut Calldata);
    fn obs_output_stop_signal_free(params: *mut Calldata);
}

/// The caller's output, live and non-NULL.
struct Live(*mut Output);

// SAFETY (every method): `obs_output_actual_stop()`,
// `obs_output_end_data_capture_internal()` and `end_data_capture_thread()`,
// the only callers, pass a live output and their own calldata (a local the
// C or `obs_output_stop_signal()` holds for the length of the call), which
// `init()` initializes before anything else reads it. The copy is the one
// `dup_last_error()` returned, freed once.
impl StopSignalFields for Live {
    type Params = *mut Calldata;
    type LastError = *mut c_char;
    fn dup_last_error(&mut self) -> *mut c_char {
        // SAFETY: see the impl.
        unsafe { obs_output_stop_signal_dup_last_error(self.0) }
    }
    fn init(&mut self, params: &mut *mut Calldata) {
        // SAFETY: see the impl.
        unsafe { obs_output_stop_signal_init(*params) }
    }
    fn set_last_error(&mut self, params: &mut *mut Calldata, last_error: &*mut c_char) {
        // SAFETY: see the impl; the copy is NULL or a string not yet freed.
        unsafe { obs_output_stop_signal_set_last_error(*params, *last_error) }
    }
    fn free_last_error(&mut self, last_error: *mut c_char) {
        // SAFETY: see the impl.
        unsafe { obs_output_stop_signal_free_last_error(last_error) }
    }
    fn stop_code(&mut self) -> i32 {
        // SAFETY: see the impl; the reason lives as long as the output. The
        // "stop" takes it (#7884).
        match unsafe { crate::ffi::output_threads::stop_code(self.0.cast()) } {
            Some((code, mut field)) => code.take(&mut field),
            // SAFETY: see the impl.
            None => unsafe { obs_output_stop_signal_stop_code(self.0) },
        }
    }
    fn set_code(&mut self, params: &mut *mut Calldata, code: i64) {
        // SAFETY: see the impl.
        unsafe { obs_output_stop_signal_set_code(*params, code) }
    }
    fn set_output(&mut self, params: &mut *mut Calldata) {
        // SAFETY: see the impl.
        unsafe { obs_output_stop_signal_set_output(self.0, *params) }
    }
    fn send(&mut self, params: &mut *mut Calldata) {
        // SAFETY: see the impl; the signal is libobs's own.
        unsafe { obs_output_stop_signal_send(self.0, *params) }
    }
    fn free(&mut self, params: &mut *mut Calldata) {
        // SAFETY: see the impl.
        unsafe { obs_output_stop_signal_free(*params) }
    }
}

/// `static inline void stop_params_init(struct obs_output *output, struct
/// calldata *params)`.
///
/// # Safety
/// As for the C function: `output` is a live output and `params` a calldata
/// the caller owns, initialized here.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_output_stop_params_init(output: *mut Output, params: *mut Calldata) {
    let mut params = params;
    stop_params_init(&mut Live(output), &mut params);
}

/// `static inline void signal_stop_params(struct obs_output *output, struct
/// calldata *params)`.
///
/// # Safety
/// As for the C function: `output` is a live output and `params` the
/// calldata `stop_params_init()` initialized, freed here.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_output_signal_stop_params(output: *mut Output, params: *mut Calldata) {
    let mut params = params;
    signal_stop_params(&mut Live(output), &mut params);
}

/// `static inline void signal_stop(struct obs_output *output)`.
///
/// # Safety
/// As for the C function: `output` is a live output.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_output_stop_signal(output: *mut Output) {
    let mut local = Calldata::zeroed();
    let mut params = &raw mut local;
    signal_stop(&mut Live(output), &mut params);
}
