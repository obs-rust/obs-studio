//! `raw_audio_monitoring_callback()` (hidden, #6792) over the real private C
//! steps: the packet's frame count, `data_active()` and the plugin's
//! `raw_audio_monitoring`, each behind a private adapter of the live
//! `libobs/obs-output-raw-audio-monitoring-callback-fields.c.h`. libobs
//! reaches it as `obs_output_raw_audio_monitoring_callback()`, through that
//! file's inline forwarder, which `start_raw_audio()` connects to the
//! monitoring mix. The order is the safe core's
//! ([`crate::output_raw_audio_monitoring_callback::raw_audio_monitoring_callback`]).
use crate::output_raw_audio_monitoring_callback::{
    RawAudioMonitoringCallbackFields, raw_audio_monitoring_callback,
};
use core::ffi::c_void;

/// `struct obs_output`, opaque here.
type Output = c_void;
/// `struct audio_data`, opaque here.
type AudioData = c_void;

unsafe extern "C" {
    fn obs_output_raw_audio_monitoring_callback_frames(input: *const AudioData) -> u32;
    fn obs_output_raw_audio_monitoring_callback_data_active(output: *mut Output) -> bool;
    fn obs_output_raw_audio_monitoring_callback_deliver(output: *mut Output, input: *mut AudioData);
}

/// The caller's output, live and non-NULL, and its packet, possibly NULL.
struct Live {
    output: *mut Output,
    input: *mut AudioData,
}

// SAFETY (every method): the output is live for the call, as the audio
// thread that calls `obs_output_raw_audio_monitoring_callback` guarantees
// (the output stays connected until `stop_raw_audio()` disconnects it); the
// packet is read only after the NULL check, as in the C.
impl RawAudioMonitoringCallbackFields for Live {
    fn has_packet(&mut self) -> bool {
        !self.input.is_null()
    }
    fn frames(&mut self) -> u32 {
        // SAFETY: see the impl; asked only for a packet that is not NULL.
        unsafe { obs_output_raw_audio_monitoring_callback_frames(self.input) }
    }
    fn data_active(&mut self) -> bool {
        // SAFETY: see the impl.
        unsafe { obs_output_raw_audio_monitoring_callback_data_active(self.output) }
    }
    fn raw_audio_monitoring(&mut self) {
        // SAFETY: see the impl; the output is connected only when it has
        // `raw_audio_monitoring`, which the C calls unchecked.
        unsafe { obs_output_raw_audio_monitoring_callback_deliver(self.output, self.input) }
    }
}

/// `static void raw_audio_monitoring_callback(void *param, struct
/// audio_data *in)`.
///
/// # Safety
/// As for the C function: `param` is a live raw output with
/// `raw_audio_monitoring`, and `in` NULL or a live packet of the
/// monitoring mix.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_output_raw_audio_monitoring_callback(
    param: *mut c_void,
    input: *mut AudioData,
) {
    raw_audio_monitoring_callback(&mut Live {
        output: param,
        input,
    });
}
