//! `hook_data_capture()` (hidden, #6917) over the real private C steps: the
//! flags, the interleave mutex and the packet reset, the callbacks'
//! addresses, the delay fields and its log line, and the encoder and raw
//! starts, each behind a private adapter of the live
//! `libobs/obs-output-hook-data-capture-fields.c.h`. libobs reaches it as
//! `obs_output_hook_data_capture()`, through that file's forwarder, which
//! `obs_output_begin_data_capture()` calls. The order is the safe core's
//! ([`crate::output_hook_data_capture`]).
pub use super::output_end_data_capture_threads::RawVideoCallback;
pub use super::output_start_stop_encoders::EncodedCallback;
use crate::output_hook_data_capture::{HookDataCaptureFields, hook_data_capture};
use core::ffi::c_void;

/// `struct obs_output`, opaque here.
type Output = c_void;

unsafe extern "C" {
    fn obs_output_hook_data_capture_flags(output: *const Output) -> u32;
    fn obs_output_hook_data_capture_lock_interleaved(output: *mut Output);
    fn obs_output_hook_data_capture_reset_packet_data(output: *mut Output);
    fn obs_output_hook_data_capture_unlock_interleaved(output: *mut Output);
    fn obs_output_hook_data_capture_interleave_packets() -> EncodedCallback;
    fn obs_output_hook_data_capture_default_encoded_callback() -> EncodedCallback;
    fn obs_output_hook_data_capture_process_delay() -> EncodedCallback;
    fn obs_output_hook_data_capture_delay_sec(output: *const Output) -> u32;
    fn obs_output_hook_data_capture_arm_delay(
        output: *mut Output,
        active_delay_ns: u64,
        delay_callback: EncodedCallback,
    );
    fn obs_output_hook_data_capture_log_delay(output: *mut Output, delay_sec: u32);
    fn obs_output_hook_data_capture_start_audio_encoders(
        output: *mut Output,
        encoded_callback: EncodedCallback,
    );
    fn obs_output_hook_data_capture_start_video_encoders(
        output: *mut Output,
        encoded_callback: EncodedCallback,
    );
    fn obs_output_hook_data_capture_default_raw_video_callback() -> RawVideoCallback;
    fn obs_output_hook_data_capture_start_raw_video(
        output: *mut Output,
        callback: RawVideoCallback,
    );
    fn obs_output_hook_data_capture_start_raw_audio(output: *mut Output);
}

/// The caller's output, live and non-NULL.
struct Live(*mut Output);

// SAFETY (every method): `obs_output_begin_data_capture()`, the only
// caller, passes a live output it holds through the call; the callbacks
// are the adapter's own addresses, passed back unchanged; the safe core
// unlocks the interleave mutex it locked before any other step.
impl HookDataCaptureFields for Live {
    type EncodedCallback = EncodedCallback;
    type RawVideoCallback = RawVideoCallback;
    fn flags(&mut self) -> u32 {
        // SAFETY: see the impl.
        unsafe { obs_output_hook_data_capture_flags(self.0) }
    }
    fn lock_interleaved(&mut self) {
        // SAFETY: see the impl.
        unsafe { obs_output_hook_data_capture_lock_interleaved(self.0) }
    }
    fn reset_packet_data(&mut self) {
        // SAFETY: see the impl; called with the interleave mutex held.
        unsafe { obs_output_hook_data_capture_reset_packet_data(self.0) }
    }
    fn unlock_interleaved(&mut self) {
        // SAFETY: see the impl; this thread holds the mutex.
        unsafe { obs_output_hook_data_capture_unlock_interleaved(self.0) }
    }
    fn interleave_packets(&mut self) -> EncodedCallback {
        // SAFETY: no arguments.
        unsafe { obs_output_hook_data_capture_interleave_packets() }
    }
    fn default_encoded_callback(&mut self) -> EncodedCallback {
        // SAFETY: no arguments.
        unsafe { obs_output_hook_data_capture_default_encoded_callback() }
    }
    fn process_delay(&mut self) -> EncodedCallback {
        // SAFETY: no arguments.
        unsafe { obs_output_hook_data_capture_process_delay() }
    }
    fn delay_sec(&mut self) -> u32 {
        // SAFETY: see the impl.
        unsafe { obs_output_hook_data_capture_delay_sec(self.0) }
    }
    fn arm_delay(&mut self, active_delay_ns: u64, delay_callback: EncodedCallback) {
        // SAFETY: see the impl.
        unsafe { obs_output_hook_data_capture_arm_delay(self.0, active_delay_ns, delay_callback) }
    }
    fn log_delay(&mut self, delay_sec: u32) {
        // SAFETY: see the impl.
        unsafe { obs_output_hook_data_capture_log_delay(self.0, delay_sec) }
    }
    fn start_audio_encoders(&mut self, encoded_callback: EncodedCallback) {
        // SAFETY: see the impl.
        unsafe { obs_output_hook_data_capture_start_audio_encoders(self.0, encoded_callback) }
    }
    fn start_video_encoders(&mut self, encoded_callback: EncodedCallback) {
        // SAFETY: see the impl.
        unsafe { obs_output_hook_data_capture_start_video_encoders(self.0, encoded_callback) }
    }
    fn default_raw_video_callback(&mut self) -> RawVideoCallback {
        // SAFETY: no arguments.
        unsafe { obs_output_hook_data_capture_default_raw_video_callback() }
    }
    fn start_raw_video(&mut self, callback: RawVideoCallback) {
        // SAFETY: see the impl.
        unsafe { obs_output_hook_data_capture_start_raw_video(self.0, callback) }
    }
    fn start_raw_audio(&mut self) {
        // SAFETY: see the impl.
        unsafe { obs_output_hook_data_capture_start_raw_audio(self.0) }
    }
}

/// `static void hook_data_capture(struct obs_output *output)`.
///
/// # Safety
/// As for the C function: `output` is a live output.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_output_hook_data_capture(output: *mut Output) {
    hook_data_capture(&mut Live(output));
}
