//! `end_data_capture_thread()` and `shutdown_unstarted_encoders_thread()`
//! (#6862) over the real private C steps: the flags and the delay, the
//! callbacks' addresses, the encoder and raw stops, the service, the delay
//! cleanup, `active`, the "deactivate" signal, the stopping event and the slot
//! shutdowns, each behind a private adapter of the live
//! `libobs/obs-output-end-data-capture-threads-fields.c.h`. The last step, and
//! the thread itself, are [`super::output_threads`]'s (#7705), which runs them
//! on the end-capture thread or on the thread that ends the capture. The order
//! is the safe core's ([`crate::output_end_data_capture_threads`]).
pub use super::output_start_stop_encoders::EncodedCallback;
use super::output_threads;
use crate::output_end_data_capture_threads::{
    EndCaptureThreadsFields, Track, end_data_capture_thread, shutdown_unstarted_encoders_thread,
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

/// The caller's output, live and non-NULL, and what
/// [`EndCaptureThreadsFields::clear_end_thread_active`] does.
struct Live<D>(*mut Output, D);

// SAFETY (every method): `obs_output_end_data_capture_internal()`, the only
// caller, passes a live output, which it keeps alive until the end-capture
// thread is joined; the callbacks are the adapter's own addresses, passed
// back unchanged; the safe core keeps `idx` below the track's array length
// and shuts down only a slot that holds an encoder.
impl<D: FnMut()> EndCaptureThreadsFields for Live<D> {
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
        (self.1)();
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

/// Which of the functions runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Work {
    /// `end_data_capture_thread()`.
    End,
    /// `shutdown_unstarted_encoders_thread()`.
    Shutdown,
}

/// The work of an end-capture thread. `finished` is its last step, which clears
/// `end_data_capture_thread_active` in the C.
///
/// # Safety
/// `output` is live.
pub unsafe fn work_with(output: *mut Output, work: Work, finished: impl FnMut()) {
    let output = &mut Live(output, finished);
    match work {
        Work::End => end_data_capture_thread(output),
        Work::Shutdown => shutdown_unstarted_encoders_thread(output),
    }
}

/// `end_data_capture_thread(output)`, on the end-capture thread or on its
/// caller's.
///
/// # Safety
/// `output` is live.
pub(crate) unsafe fn run_end_thread(output: *mut Output) {
    // SAFETY: the caller's.
    let _using = unsafe { output_threads::end_thread(output) };
    // SAFETY: the caller's.
    unsafe { work_with(output, Work::End, || output_threads::end_finished(output)) };
}

/// `shutdown_unstarted_encoders_thread(output)`, on the end-capture thread.
///
/// # Safety
/// `output` is live.
pub(crate) unsafe fn run_shutdown_thread(output: *mut Output) {
    // SAFETY: the caller's.
    unsafe {
        work_with(output, Work::Shutdown, || {
            output_threads::end_finished(output);
        });
    };
}
