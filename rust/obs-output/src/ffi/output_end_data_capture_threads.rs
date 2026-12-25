//! `end_data_capture_thread()`, `shutdown_unstarted_encoders()` and
//! `shutdown_unstarted_encoders_thread()` (hidden, #6862) over the real
//! private C steps: the flags and the delay, the callbacks' addresses, the
//! encoder and raw stops, the service, the delay cleanup, the atomics, the
//! "deactivate" signal, the stopping event and the slot shutdowns, each
//! behind a private adapter of the live
//! `libobs/obs-output-end-data-capture-threads-fields.c.h`. libobs reaches
//! them as `obs_output_end_data_capture_thread()`,
//! `obs_output_shutdown_unstarted_encoders()` and
//! `obs_output_shutdown_unstarted_encoders_thread()`, through that file's
//! forwarders, which `obs_output_end_data_capture_internal()` starts on the
//! end-capture thread or runs inline. The order is the safe core's
//! ([`crate::output_end_data_capture_threads`]).
pub use super::output_start_stop_encoders::EncodedCallback;
use crate::output_end_data_capture_threads::{
    EndCaptureThreadsFields, Track, end_data_capture_thread, shutdown_unstarted_encoders,
    shutdown_unstarted_encoders_thread,
};
use core::ffi::c_void;

/// `struct obs_output`, opaque here.
type Output = c_void;

/// `void (*)(void *param, struct video_data *frame)`, the raw video
/// callback, passed through unchanged.
pub type RawVideoCallback = Option<unsafe extern "C" fn(*mut c_void, *mut c_void)>;

unsafe extern "C" {
    fn obs_output_end_capture_threads_flags(output: *const Output) -> u32;
    fn obs_output_end_capture_threads_active_delay_ns(output: *const Output) -> u64;
    fn obs_output_end_capture_threads_process_delay() -> EncodedCallback;
    fn obs_output_end_capture_threads_interleave_packets() -> EncodedCallback;
    fn obs_output_end_capture_threads_default_encoded_callback() -> EncodedCallback;
    fn obs_output_end_capture_threads_stop_video_encoders(
        output: *mut Output,
        encoded_callback: EncodedCallback,
    );
    fn obs_output_end_capture_threads_stop_audio_encoders(
        output: *mut Output,
        encoded_callback: EncodedCallback,
    );
    fn obs_output_end_capture_threads_default_raw_video_callback() -> RawVideoCallback;
    fn obs_output_end_capture_threads_stop_raw_video(
        output: *mut Output,
        callback: RawVideoCallback,
    );
    fn obs_output_end_capture_threads_stop_raw_audio(output: *mut Output);
    fn obs_output_end_capture_threads_deactivate_service(output: *mut Output);
    fn obs_output_end_capture_threads_cleanup_delay(output: *mut Output);
    fn obs_output_end_capture_threads_clear_active(output: *mut Output);
    fn obs_output_end_capture_threads_signal_deactivate(output: *mut Output);
    fn obs_output_end_capture_threads_signal_stopping(output: *mut Output);
    fn obs_output_end_capture_threads_clear_end_thread_active(output: *mut Output);
    fn obs_output_end_capture_threads_has_encoder(
        output: *const Output,
        video: bool,
        idx: usize,
    ) -> bool;
    fn obs_output_end_capture_threads_shutdown_unstarted(
        output: *mut Output,
        video: bool,
        idx: usize,
    );
}

/// The caller's output, live and non-NULL.
struct Live(*mut Output);

// SAFETY (every method): `obs_output_end_data_capture_internal()`, the only
// caller, passes a live output, which it keeps alive until the end-capture
// thread is joined; the callbacks are the adapter's own addresses, passed
// back unchanged; the safe core keeps `idx` below the track's array length
// and shuts down only a slot that holds an encoder.
impl EndCaptureThreadsFields for Live {
    type EncodedCallback = EncodedCallback;
    type RawVideoCallback = RawVideoCallback;
    fn flags(&mut self) -> u32 {
        // SAFETY: see the impl.
        unsafe { obs_output_end_capture_threads_flags(self.0) }
    }
    fn active_delay_ns(&mut self) -> u64 {
        // SAFETY: see the impl.
        unsafe { obs_output_end_capture_threads_active_delay_ns(self.0) }
    }
    fn process_delay(&mut self) -> EncodedCallback {
        // SAFETY: no arguments.
        unsafe { obs_output_end_capture_threads_process_delay() }
    }
    fn interleave_packets(&mut self) -> EncodedCallback {
        // SAFETY: no arguments.
        unsafe { obs_output_end_capture_threads_interleave_packets() }
    }
    fn default_encoded_callback(&mut self) -> EncodedCallback {
        // SAFETY: no arguments.
        unsafe { obs_output_end_capture_threads_default_encoded_callback() }
    }
    fn stop_video_encoders(&mut self, encoded_callback: EncodedCallback) {
        // SAFETY: see the impl.
        unsafe { obs_output_end_capture_threads_stop_video_encoders(self.0, encoded_callback) }
    }
    fn stop_audio_encoders(&mut self, encoded_callback: EncodedCallback) {
        // SAFETY: see the impl.
        unsafe { obs_output_end_capture_threads_stop_audio_encoders(self.0, encoded_callback) }
    }
    fn default_raw_video_callback(&mut self) -> RawVideoCallback {
        // SAFETY: no arguments.
        unsafe { obs_output_end_capture_threads_default_raw_video_callback() }
    }
    fn stop_raw_video(&mut self, callback: RawVideoCallback) {
        // SAFETY: see the impl.
        unsafe { obs_output_end_capture_threads_stop_raw_video(self.0, callback) }
    }
    fn stop_raw_audio(&mut self) {
        // SAFETY: see the impl.
        unsafe { obs_output_end_capture_threads_stop_raw_audio(self.0) }
    }
    fn deactivate_service(&mut self) {
        // SAFETY: see the impl.
        unsafe { obs_output_end_capture_threads_deactivate_service(self.0) }
    }
    fn cleanup_delay(&mut self) {
        // SAFETY: see the impl.
        unsafe { obs_output_end_capture_threads_cleanup_delay(self.0) }
    }
    fn clear_active(&mut self) {
        // SAFETY: see the impl.
        unsafe { obs_output_end_capture_threads_clear_active(self.0) }
    }
    fn signal_deactivate(&mut self) {
        // SAFETY: see the impl; the signal is libobs's own.
        unsafe { obs_output_end_capture_threads_signal_deactivate(self.0) }
    }
    fn finish_owed_stop(&mut self) {
        // SAFETY: see the impl.
        unsafe { super::output_actual_stop::finish_owed_stop(self.0) }
    }
    fn signal_stopping(&mut self) {
        // SAFETY: see the impl.
        unsafe { obs_output_end_capture_threads_signal_stopping(self.0) }
    }
    fn clear_end_thread_active(&mut self) {
        // SAFETY: see the impl.
        unsafe { obs_output_end_capture_threads_clear_end_thread_active(self.0) }
    }
    fn has_encoder(&mut self, track: Track, idx: usize) -> bool {
        // SAFETY: see the impl.
        unsafe { obs_output_end_capture_threads_has_encoder(self.0, track == Track::Video, idx) }
    }
    fn shutdown_unstarted(&mut self, track: Track, idx: usize) {
        // SAFETY: see the impl.
        unsafe {
            obs_output_end_capture_threads_shutdown_unstarted(self.0, track == Track::Video, idx);
        }
    }
}

/// `static void *end_data_capture_thread(void *data)`.
///
/// # Safety
/// As for the C function: `data` is a live output.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_output_end_data_capture_thread(data: *mut c_void) -> *mut c_void {
    // SAFETY: the caller's.
    let _using = unsafe { super::output_threads::end_thread(data) };
    end_data_capture_thread(&mut Live(data));
    core::ptr::null_mut()
}

/// `static void shutdown_unstarted_encoders(obs_output_t *output)`.
///
/// # Safety
/// As for the C function: `output` is a live output.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_output_shutdown_unstarted_encoders(output: *mut Output) {
    shutdown_unstarted_encoders(&mut Live(output));
}

/// `static void *shutdown_unstarted_encoders_thread(void *data)`.
///
/// # Safety
/// As for the C function: `data` is a live output.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_output_shutdown_unstarted_encoders_thread(
    data: *mut c_void,
) -> *mut c_void {
    shutdown_unstarted_encoders_thread(&mut Live(data));
    core::ptr::null_mut()
}
