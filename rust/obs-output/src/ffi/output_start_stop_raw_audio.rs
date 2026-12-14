//! `start_raw_audio()` and `stop_raw_audio()` (hidden, #6812) over the real
//! private C steps: the plugin's `raw_audio2`, `raw_audio` and
//! `raw_audio_monitoring` tests, the mixer mask, the core's monitoring mix
//! test and each connect and disconnect, each behind a private adapter of
//! the live `libobs/obs-output-start-stop-raw-audio-fields.c.h`. libobs
//! reaches them as `obs_output_start_raw_audio()` and
//! `obs_output_stop_raw_audio()`, through that file's inline forwarders,
//! which `hook_data_capture()` and `end_data_capture_thread()` call. The
//! order is the safe core's
//! ([`crate::output_start_stop_raw_audio::start_raw_audio`] and
//! [`crate::output_start_stop_raw_audio::stop_raw_audio`]).
use crate::output_start_stop_raw_audio::{
    StartStopRawAudioFields, start_raw_audio, stop_raw_audio,
};
use core::ffi::c_void;

/// `struct obs_output`, opaque here.
type Output = c_void;

unsafe extern "C" {
    fn obs_output_start_stop_raw_audio_has_raw_audio2(output: *const Output) -> bool;
    fn obs_output_start_stop_raw_audio_has_raw_audio(output: *const Output) -> bool;
    fn obs_output_start_stop_raw_audio_has_raw_audio_monitoring(output: *const Output) -> bool;
    fn obs_output_start_stop_raw_audio_mixer_mask(output: *const Output) -> usize;
    fn obs_output_start_stop_raw_audio_has_monitoring_mix() -> bool;
    fn obs_output_start_stop_raw_audio_connect(output: *mut Output, mix_idx: usize);
    fn obs_output_start_stop_raw_audio_disconnect(output: *mut Output, mix_idx: usize);
    fn obs_output_start_stop_raw_audio_monitoring_connect(output: *mut Output);
    fn obs_output_start_stop_raw_audio_monitoring_disconnect(output: *mut Output);
}

/// The caller's output, live and non-NULL.
struct Live(*mut Output);

// SAFETY (every method): `hook_data_capture()` and
// `end_data_capture_thread()`, the only callers, pass a live raw output
// with audio; the core (and its monitoring mix, when set) outlives every
// output.
impl StartStopRawAudioFields for Live {
    fn has_raw_audio2(&mut self) -> bool {
        // SAFETY: see the impl.
        unsafe { obs_output_start_stop_raw_audio_has_raw_audio2(self.0) }
    }
    fn has_raw_audio(&mut self) -> bool {
        // SAFETY: see the impl.
        unsafe { obs_output_start_stop_raw_audio_has_raw_audio(self.0) }
    }
    fn mixer_mask(&mut self) -> usize {
        // SAFETY: see the impl.
        unsafe { obs_output_start_stop_raw_audio_mixer_mask(self.0) }
    }
    fn connect(&mut self, mix_idx: usize) {
        // SAFETY: see the impl; `mix_idx` is below `MAX_AUDIO_MIXES`, and
        // `audio_output_connect()` refuses any other.
        unsafe { obs_output_start_stop_raw_audio_connect(self.0, mix_idx) }
    }
    fn disconnect(&mut self, mix_idx: usize) {
        // SAFETY: as for `connect`.
        unsafe { obs_output_start_stop_raw_audio_disconnect(self.0, mix_idx) }
    }
    fn has_raw_audio_monitoring(&mut self) -> bool {
        // SAFETY: see the impl.
        unsafe { obs_output_start_stop_raw_audio_has_raw_audio_monitoring(self.0) }
    }
    fn has_monitoring_mix(&mut self) -> bool {
        // SAFETY: see the impl.
        unsafe { obs_output_start_stop_raw_audio_has_monitoring_mix() }
    }
    fn monitoring_connect(&mut self) {
        // SAFETY: see the impl; asked only once the monitoring mix is set.
        unsafe { obs_output_start_stop_raw_audio_monitoring_connect(self.0) }
    }
    fn monitoring_disconnect(&mut self) {
        // SAFETY: as for `monitoring_connect`.
        unsafe { obs_output_start_stop_raw_audio_monitoring_disconnect(self.0) }
    }
}

/// `static inline void start_raw_audio(obs_output_t *output)`.
///
/// # Safety
/// As for the C function: `output` is a live output.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_output_start_raw_audio(output: *mut Output) {
    start_raw_audio(&mut Live(output));
}

/// `static inline void stop_raw_audio(obs_output_t *output)`.
///
/// # Safety
/// As for the C function: `output` is a live output.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_output_stop_raw_audio(output: *mut Output) {
    stop_raw_audio(&mut Live(output));
}
