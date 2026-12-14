//! `reset_raw_output()` (hidden, #6774) over the real private C steps: the
//! raw audio buffers, the mix's and the set conversion's audio info,
//! `get_audio_planes()` and `get_audio_size()`, the audio fields, the start
//! timestamps and `pause_reset()`, each behind a private adapter of the live
//! `libobs/obs-output-reset-raw-output-fields.c.h`. libobs reaches it as
//! `obs_output_reset_raw_output()`, through that file's forwarder, which
//! `obs_output_begin_data_capture_internal()` calls on a raw output's first
//! start. The order and the fill are the safe core's
//! ([`crate::output_reset_raw_output::reset_raw_output`]).
use crate::encoder_size::AudioFill;
use crate::output_reset_raw_output::{ResetRawOutputFields, reset_raw_output};
use core::ffi::{c_int, c_void};

/// `struct obs_output`, opaque here.
type Output = c_void;

unsafe extern "C" {
    fn obs_output_reset_raw_output_clear_buffers(output: *mut Output);
    fn obs_output_reset_raw_output_has_audio(output: *const Output) -> bool;
    fn obs_output_reset_raw_output_mix_info(
        output: *const Output,
        samples_per_sec: *mut u32,
        format: *mut c_int,
        speakers: *mut c_int,
    );
    fn obs_output_reset_raw_output_conversion_set(output: *const Output) -> bool;
    fn obs_output_reset_raw_output_conversion(
        output: *const Output,
        samples_per_sec: *mut u32,
        format: *mut c_int,
        speakers: *mut c_int,
    );
    fn obs_output_reset_raw_output_audio_planes(format: c_int, speakers: c_int) -> usize;
    fn obs_output_reset_raw_output_audio_frame_size(format: c_int, speakers: c_int) -> usize;
    fn obs_output_reset_raw_output_set_sample_rate(output: *mut Output, samples_per_sec: u32);
    fn obs_output_reset_raw_output_set_planes(output: *mut Output, planes: usize);
    fn obs_output_reset_raw_output_clear_total_audio_frames(output: *mut Output);
    fn obs_output_reset_raw_output_set_audio_size(output: *mut Output, audio_size: usize);
    fn obs_output_reset_raw_output_clear_start_timestamps(output: *mut Output);
    fn obs_output_reset_raw_output_pause_reset(output: *mut Output);
}

/// The caller's output, live and non-NULL.
struct Live {
    output: *mut Output,
}

/// One of the info getters: `(output, &rate, &format, &speakers)`.
type InfoGetter = unsafe extern "C" fn(*const Output, *mut u32, *mut c_int, *mut c_int);

impl Live {
    fn info(&self, getter: InfoGetter) -> AudioFill {
        let mut out = AudioFill::default();
        // SAFETY: see the impl below; the three out-pointers are locals.
        unsafe {
            getter(
                self.output,
                &raw mut out.samples_per_sec,
                &raw mut out.format,
                &raw mut out.speakers,
            );
        }
        out
    }
}

// SAFETY (every method): the output is live for the call, as
// `obs_output_begin_data_capture_internal()`, the only caller, holds it;
// each adapter reads or writes a field or runs one step of the C on it.
impl ResetRawOutputFields for Live {
    fn clear_raw_audio_buffers(&mut self) {
        // SAFETY: see the impl.
        unsafe { obs_output_reset_raw_output_clear_buffers(self.output) }
    }
    fn has_audio(&mut self) -> bool {
        // SAFETY: see the impl.
        unsafe { obs_output_reset_raw_output_has_audio(self.output) }
    }
    fn mix_info(&mut self) -> AudioFill {
        // The safe core asks only after `has_audio()`, so the mix is set,
        // as for the C.
        self.info(obs_output_reset_raw_output_mix_info)
    }
    fn conversion_set(&mut self) -> bool {
        // SAFETY: see the impl.
        unsafe { obs_output_reset_raw_output_conversion_set(self.output) }
    }
    fn conversion(&mut self) -> AudioFill {
        self.info(obs_output_reset_raw_output_conversion)
    }
    fn audio_planes(&mut self, info: AudioFill) -> usize {
        // SAFETY: pure arithmetic on the two values.
        unsafe { obs_output_reset_raw_output_audio_planes(info.format, info.speakers) }
    }
    fn audio_frame_size(&mut self, info: AudioFill) -> usize {
        // SAFETY: pure arithmetic on the two values.
        unsafe { obs_output_reset_raw_output_audio_frame_size(info.format, info.speakers) }
    }
    fn set_sample_rate(&mut self, samples_per_sec: u32) {
        // SAFETY: see the impl.
        unsafe { obs_output_reset_raw_output_set_sample_rate(self.output, samples_per_sec) }
    }
    fn set_planes(&mut self, planes: usize) {
        // SAFETY: see the impl.
        unsafe { obs_output_reset_raw_output_set_planes(self.output, planes) }
    }
    fn clear_total_audio_frames(&mut self) {
        // SAFETY: see the impl.
        unsafe { obs_output_reset_raw_output_clear_total_audio_frames(self.output) }
    }
    fn set_audio_size(&mut self, audio_size: usize) {
        // SAFETY: see the impl.
        unsafe { obs_output_reset_raw_output_set_audio_size(self.output, audio_size) }
    }
    fn clear_start_timestamps(&mut self) {
        // SAFETY: see the impl.
        unsafe { obs_output_reset_raw_output_clear_start_timestamps(self.output) }
    }
    fn pause_reset(&mut self) {
        // SAFETY: see the impl.
        unsafe { obs_output_reset_raw_output_pause_reset(self.output) }
    }
}

/// `static void reset_raw_output(obs_output_t *output)`.
///
/// # Safety
/// As for the C function: `output` is a live output.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_output_reset_raw_output(output: *mut Output) {
    reset_raw_output(&mut Live { output });
}
