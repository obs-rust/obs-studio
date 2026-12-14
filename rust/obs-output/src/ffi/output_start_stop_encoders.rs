//! `start_audio_encoders()`, `start_video_encoders()`,
//! `stop_audio_encoders()` and `stop_video_encoders()` (hidden, #6821)
//! over the real private C steps: the slot test and `obs_encoder_start()`
//! or `obs_encoder_stop()` on the slot's encoder, each behind a private
//! adapter of the live `libobs/obs-output-start-stop-encoders-fields.c.h`.
//! libobs reaches them as `obs_output_start_audio_encoders()` and its three
//! siblings, through that file's inline forwarders, which
//! `hook_data_capture()` and `end_data_capture_thread()` call. The order is
//! the safe core's ([`crate::output_start_stop_encoders`]).
use crate::output_start_stop_encoders::{
    StartStopEncodersFields, Track, start_audio_encoders, start_video_encoders,
    stop_audio_encoders, stop_video_encoders,
};
use core::ffi::c_void;

/// `struct obs_output`, opaque here.
type Output = c_void;

/// `encoded_callback_t`: `void (*)(void *data, struct encoder_packet
/// *packet, struct encoder_packet_time *frame_time)`, passed through
/// unchanged (NULL included).
pub type EncodedCallback = Option<unsafe extern "C" fn(*mut c_void, *mut c_void, *mut c_void)>;

unsafe extern "C" {
    fn obs_output_start_stop_encoders_has(output: *const Output, video: bool, idx: usize) -> bool;
    fn obs_output_start_stop_encoders_start(
        output: *mut Output,
        video: bool,
        idx: usize,
        encoded_callback: EncodedCallback,
    );
    fn obs_output_start_stop_encoders_stop(
        output: *mut Output,
        video: bool,
        idx: usize,
        encoded_callback: EncodedCallback,
    );
}

/// The caller's output, live and non-NULL.
struct Live(*mut Output);

// SAFETY (every method): `hook_data_capture()` and
// `end_data_capture_thread()`, the only callers, pass a live encoded output;
// the safe core keeps `idx` below the track's array length, and asks for a
// start or stop only on a slot that holds an encoder.
impl StartStopEncodersFields for Live {
    type Callback = EncodedCallback;
    fn has_encoder(&mut self, track: Track, idx: usize) -> bool {
        // SAFETY: see the impl.
        unsafe { obs_output_start_stop_encoders_has(self.0, track == Track::Video, idx) }
    }
    fn start(&mut self, track: Track, idx: usize, encoded_callback: EncodedCallback) {
        // SAFETY: see the impl.
        unsafe {
            obs_output_start_stop_encoders_start(
                self.0,
                track == Track::Video,
                idx,
                encoded_callback,
            );
        }
    }
    fn stop(&mut self, track: Track, idx: usize, encoded_callback: EncodedCallback) {
        // SAFETY: see the impl.
        unsafe {
            obs_output_start_stop_encoders_stop(
                self.0,
                track == Track::Video,
                idx,
                encoded_callback,
            );
        }
    }
}

/// `static inline void start_audio_encoders(struct obs_output *output,
/// encoded_callback_t encoded_callback)`.
///
/// # Safety
/// As for the C function: `output` is a live output.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_output_start_audio_encoders(
    output: *mut Output,
    encoded_callback: EncodedCallback,
) {
    start_audio_encoders(&mut Live(output), encoded_callback);
}

/// `static inline void start_video_encoders(struct obs_output *output,
/// encoded_callback_t encoded_callback)`.
///
/// # Safety
/// As for the C function: `output` is a live output.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_output_start_video_encoders(
    output: *mut Output,
    encoded_callback: EncodedCallback,
) {
    start_video_encoders(&mut Live(output), encoded_callback);
}

/// `static inline void stop_audio_encoders(obs_output_t *output,
/// encoded_callback_t encoded_callback)`.
///
/// # Safety
/// As for the C function: `output` is a live output.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_output_stop_audio_encoders(
    output: *mut Output,
    encoded_callback: EncodedCallback,
) {
    stop_audio_encoders(&mut Live(output), encoded_callback);
}

/// `static inline void stop_video_encoders(obs_output_t *output,
/// encoded_callback_t encoded_callback)`.
///
/// # Safety
/// As for the C function: `output` is a live output.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_output_stop_video_encoders(
    output: *mut Output,
    encoded_callback: EncodedCallback,
) {
    stop_video_encoders(&mut Live(output), encoded_callback);
}
