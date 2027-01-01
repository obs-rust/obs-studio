//! `default_raw_audio_callback()` (hidden, #6757) over the real private C
//! steps: `data_active()`, `prepare_audio()`, the pause check, the output's
//! audio start, sample size, planes, sample rate and frame count, its
//! per-mix plane buffers and block scratch, its pause mutex and
//! `pause.ts_offset`, the output profiler and the plugin's `raw_audio2` or
//! `raw_audio`, each behind a private adapter of the live
//! `libobs/obs-output-raw-audio-callback-fields.c.h`. libobs reaches it as
//! `obs_output_raw_audio_callback()`, through that file's inline forwarder,
//! which `hook_data_capture()` connects to each mix. The packets are
//! `struct audio_data`s ([`AudioData`]); the order is the safe core's
//! ([`crate::output_raw_audio_callback::raw_audio_callback`]).
use crate::output_raw_audio_callback::{AudioData, RawAudioCallbackFields, raw_audio_callback};
use core::ffi::c_void;
use core::ptr::NonNull;
use obs_core::ffi::pause_record::{PausePtr, PauseRecord};

/// `struct obs_output`, opaque here.
type Output = c_void;

unsafe extern "C" {
    fn obs_output_raw_audio_callback_data_active(output: *mut Output) -> bool;
    fn obs_output_raw_audio_callback_prepare(
        output: *mut Output,
        input: *const AudioData,
        out: *mut AudioData,
    ) -> bool;
    fn obs_output_raw_audio_callback_pause_check(output: *mut Output, out: *mut AudioData) -> bool;
    fn obs_output_raw_audio_callback_start_ts(output: *const Output) -> u64;
    fn obs_output_raw_audio_callback_set_start_ts(output: *mut Output, ts: u64);
    fn obs_output_raw_audio_callback_audio_size(output: *const Output) -> usize;
    fn obs_output_raw_audio_callback_planes(output: *const Output) -> usize;
    fn obs_output_raw_audio_callback_push(
        output: *mut Output,
        mix_idx: usize,
        plane: usize,
        data: *const u8,
        size: usize,
    );
    fn obs_output_raw_audio_callback_buffered(output: *const Output, mix_idx: usize) -> usize;
    fn obs_output_raw_audio_callback_pop(
        output: *mut Output,
        mix_idx: usize,
        plane: usize,
        size: usize,
    ) -> *mut u8;
    fn obs_output_raw_audio_callback_sample_rate(output: *const Output) -> usize;
    fn obs_output_raw_audio_callback_total_frames(output: *const Output) -> usize;
    fn obs_output_raw_audio_callback_set_total_frames(output: *mut Output, frames: usize);
    fn obs_output_raw_audio_callback_frames_to_ns(sample_rate: usize, frames: u64) -> u64;
    fn obs_output_raw_audio_callback_profiler_begin() -> u64;
    fn obs_output_raw_audio_callback_profiler_end(output: *mut Output, start: u64);
    fn obs_output_raw_audio_callback_has_raw_audio2(output: *const Output) -> bool;
    fn obs_output_raw_audio_callback_raw_audio2(
        output: *mut Output,
        mix_idx: usize,
        out: *mut AudioData,
    );
    fn obs_output_raw_audio_callback_raw_audio(output: *mut Output, out: *mut AudioData);
}

/// The caller's output and packet, live and non-NULL.
struct Live {
    output: *mut Output,
    input: *const AudioData,
    /// The pause record, while the core holds its mutex.
    pause: Option<PauseRecord>,
}

// SAFETY (every method): the output is live for the call, as the caller of
// `obs_output_raw_audio_callback` guarantees, and `mix_idx` is the mix the
// audio thread calls it for, below `MAX_AUDIO_MIXES`; each adapter reads or
// writes one field of it, moves bytes
// between a plane's buffer and its scratch (`plane` below `MAX_AV_PLANES`,
// the core's bound), or calls the helper or plugin callback the C calls,
// with the core's own local packet.
impl RawAudioCallbackFields for Live {
    fn data_active(&mut self) -> bool {
        // SAFETY: see the impl.
        unsafe { obs_output_raw_audio_callback_data_active(self.output) }
    }
    fn prepare_audio(&mut self, out: &mut AudioData) -> bool {
        // SAFETY: see the impl; the caller's packet is readable and `out`
        // the core's own.
        unsafe { obs_output_raw_audio_callback_prepare(self.output, self.input, out) }
    }
    fn pause_check(&mut self, out: &mut AudioData) -> bool {
        // SAFETY: see the impl.
        unsafe { obs_output_raw_audio_callback_pause_check(self.output, out) }
    }
    fn audio_start_ts(&mut self) -> u64 {
        // SAFETY: see the impl.
        unsafe { obs_output_raw_audio_callback_start_ts(self.output) }
    }
    fn set_audio_start_ts(&mut self, ts: u64) {
        // SAFETY: see the impl.
        unsafe { obs_output_raw_audio_callback_set_start_ts(self.output, ts) }
    }
    fn audio_size(&mut self) -> usize {
        // SAFETY: see the impl.
        unsafe { obs_output_raw_audio_callback_audio_size(self.output) }
    }
    fn planes(&mut self) -> usize {
        // SAFETY: see the impl.
        unsafe { obs_output_raw_audio_callback_planes(self.output) }
    }
    fn push(&mut self, mix_idx: usize, plane: usize, data: *const u8, size: usize) {
        // SAFETY: see the impl; `data` is the packet's plane, `size` the
        // bytes the C pushes from it.
        unsafe { obs_output_raw_audio_callback_push(self.output, mix_idx, plane, data, size) }
    }
    fn buffered(&mut self, mix_idx: usize) -> usize {
        // SAFETY: see the impl.
        unsafe { obs_output_raw_audio_callback_buffered(self.output, mix_idx) }
    }
    fn pop(&mut self, mix_idx: usize, plane: usize, size: usize) -> *mut u8 {
        // SAFETY: see the impl; `size` is one block, which the scratch
        // holds.
        unsafe { obs_output_raw_audio_callback_pop(self.output, mix_idx, plane, size) }
    }
    fn sample_rate(&mut self) -> usize {
        // SAFETY: see the impl.
        unsafe { obs_output_raw_audio_callback_sample_rate(self.output) }
    }
    fn total_audio_frames(&mut self) -> usize {
        // SAFETY: see the impl.
        unsafe { obs_output_raw_audio_callback_total_frames(self.output) }
    }
    fn set_total_audio_frames(&mut self, frames: usize) {
        // SAFETY: see the impl.
        unsafe { obs_output_raw_audio_callback_set_total_frames(self.output, frames) }
    }
    fn frames_to_ns(&mut self, sample_rate: usize, frames: u64) -> u64 {
        // SAFETY: a pure helper.
        unsafe { obs_output_raw_audio_callback_frames_to_ns(sample_rate, frames) }
    }
    fn lock_pause(&mut self) {
        // SAFETY: see the impl; the core locks once, and `unlock_pause` ends it.
        self.pause = Some(unsafe {
            PauseRecord::lock(PausePtr::of_output(NonNull::new_unchecked(self.output)))
        });
    }
    fn ts_offset(&mut self) -> u64 {
        self.pause.as_ref().map_or(0, PauseRecord::offset)
    }
    fn unlock_pause(&mut self) {
        self.pause = None;
    }
    fn profiler_begin(&mut self) -> u64 {
        // SAFETY: no arguments.
        unsafe { obs_output_raw_audio_callback_profiler_begin() }
    }
    fn profiler_end(&mut self, start: u64) {
        // SAFETY: see the impl.
        unsafe { obs_output_raw_audio_callback_profiler_end(self.output, start) }
    }
    fn has_raw_audio2(&mut self) -> bool {
        // SAFETY: see the impl.
        unsafe { obs_output_raw_audio_callback_has_raw_audio2(self.output) }
    }
    fn raw_audio2(&mut self, mix_idx: usize, out: &mut AudioData) {
        // SAFETY: see the impl; the core calls it only after
        // `has_raw_audio2` said the plugin has one.
        unsafe { obs_output_raw_audio_callback_raw_audio2(self.output, mix_idx, out) }
    }
    fn raw_audio(&mut self, out: &mut AudioData) {
        // SAFETY: see the impl; a raw output without `raw_audio2` has
        // `raw_audio`, as the C assumes.
        unsafe { obs_output_raw_audio_callback_raw_audio(self.output, out) }
    }
}

/// `static void default_raw_audio_callback(void *param, size_t mix_idx,
/// struct audio_data *in)`.
///
/// # Safety
/// As for the C function: `param` is a live raw output connected to mix
/// `mix_idx`, and `input` a readable packet with the output's planes. The
/// packet is only read, by `prepare_audio()`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_output_raw_audio_callback(
    param: *mut c_void,
    mix_idx: usize,
    input: *mut AudioData,
) {
    raw_audio_callback(
        &mut Live {
            output: param,
            input: input.cast_const(),
            pause: None,
        },
        mix_idx,
    );
}
