//! C ABI for `libobs/obs-source-audio-render-steps.c.h`:
//! `obs_source_audio_render()`, what the audio mix thread (`obs-audio.c`
//! and the Rust `audio_callback()`) calls for each source on every tick,
//! with its custom, submix and tick steps. Declared in `obs-internal.h`
//! without `EXPORT`, so the shim stays hidden (`rust-hidden.d`).
//!
//! Runs the safe core ([`crate::audio_render_steps`]) over the C-owned
//! source: every field, `audio_buf_mutex`, the buffers, the input deques,
//! the memsets, the peek and the memcpy, the plugin's `audio_render` and
//! `audio_mix`, `obs_source_apply_audio_volume()` and
//! `obs_source_output_audio()` are one access each through the adapters of
//! `obs-source-audio-render-steps-fields.c.h`. The callbacks get a
//! `struct obs_source_audio_mix` or `struct audio_output_data` mirrored
//! here; the slots past the tick's channels, which the C leaves
//! uninitialized, are null. Like the C, nothing checks the source: the
//! callers pass a live one.
//!
//! No intentional differences from C.

use core::ffi::c_void;

use crate::audio_render_steps::{self, Host, MAX_AUDIO_MIXES};

/// `MAX_AUDIO_CHANNELS` (checked in the adapters).
pub const MAX_AUDIO_CHANNELS: usize = 8;

/// `struct audio_output_data`.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct AudioOutputData {
    /// `float *data[MAX_AUDIO_CHANNELS]`.
    pub data: [*mut f32; MAX_AUDIO_CHANNELS],
}

/// `struct obs_source_audio_mix`.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct AudioMix {
    /// `struct audio_output_data output[MAX_AUDIO_MIXES]`.
    pub output: [AudioOutputData; MAX_AUDIO_MIXES],
}

const NO_PLANES: AudioOutputData = AudioOutputData {
    data: [core::ptr::null_mut(); MAX_AUDIO_CHANNELS],
};

unsafe extern "C" {
    fn obs_source_audio_render_steps_has_output_buffer(source: *const c_void) -> bool;
    fn obs_source_audio_render_steps_has_audio_render(source: *const c_void) -> bool;
    fn obs_source_audio_render_steps_has_context_data(source: *const c_void) -> bool;
    fn obs_source_audio_render_steps_has_audio_mix(source: *const c_void) -> bool;
    fn obs_source_audio_render_steps_is_submix(source: *const c_void) -> bool;
    fn obs_source_audio_render_steps_lock(source: *mut c_void);
    fn obs_source_audio_render_steps_unlock(source: *mut c_void);
    fn obs_source_audio_render_steps_set_audio_pending(source: *mut c_void, pending: bool);
    fn obs_source_audio_render_steps_audio_ts(source: *const c_void) -> u64;
    fn obs_source_audio_render_steps_set_audio_ts(source: *mut c_void, ts: u64);
    fn obs_source_audio_render_steps_audio_mixers(source: *const c_void) -> u32;
    fn obs_source_audio_render_steps_input_size(source: *const c_void) -> usize;
    fn obs_source_audio_render_steps_output_buf(
        source: *mut c_void,
        mix: usize,
        channel: usize,
    ) -> *mut f32;
    fn obs_source_audio_render_steps_mix_buf(source: *mut c_void, channel: usize) -> *mut f32;
    fn obs_source_audio_render_steps_clear_output(source: *mut c_void, mix: usize, bytes: usize);
    fn obs_source_audio_render_steps_clear_mix_buf(source: *mut c_void, bytes: usize);
    fn obs_source_audio_render_steps_peek_input(source: *mut c_void, channel: usize, size: usize);
    fn obs_source_audio_render_steps_copy_output(
        source: *mut c_void,
        mix: usize,
        channel: usize,
        size: usize,
    );
    fn obs_source_audio_render_steps_audio_render(
        source: *mut c_void,
        ts: *mut u64,
        audio_data: *mut AudioMix,
        mixers: u32,
        channels: usize,
        sample_rate: usize,
    ) -> bool;
    fn obs_source_audio_render_steps_audio_mix(
        source: *mut c_void,
        ts: *mut u64,
        audio_data: *mut AudioOutputData,
        channels: usize,
        sample_rate: usize,
    ) -> bool;
    fn obs_source_audio_render_steps_apply_volume(
        source: *mut c_void,
        mixers: u32,
        channels: usize,
        sample_rate: usize,
    );
    fn obs_source_audio_render_steps_output_audio(
        source: *mut c_void,
        audio_data: *const AudioOutputData,
        channels: usize,
        sample_rate: usize,
        ts: u64,
    );
}

/// The caller's live source.
#[derive(Clone, Copy)]
struct Source(*mut c_void);

/// The live libobs source the caller hands over.
struct Libobs;

// SAFETY (every method): `source` is the caller's live, non-null source;
// the buffer methods run only on the routes that found its output buffer
// (and, for the submix, its `audio_mix`, which comes with the mix buffer),
// with a mix below MAX_AUDIO_MIXES and channels at most MAX_AUDIO_CHANNELS,
// as libobs calls it.
impl Host for Libobs {
    type Source = Source;
    type Mix = AudioMix;
    type Planes = AudioOutputData;

    fn has_output_buffer(&self, source: Source) -> bool {
        // SAFETY: a live source.
        unsafe { obs_source_audio_render_steps_has_output_buffer(source.0) }
    }
    fn has_audio_render(&self, source: Source) -> bool {
        // SAFETY: a live source.
        unsafe { obs_source_audio_render_steps_has_audio_render(source.0) }
    }
    fn has_context_data(&self, source: Source) -> bool {
        // SAFETY: a live source.
        unsafe { obs_source_audio_render_steps_has_context_data(source.0) }
    }
    fn has_audio_mix(&self, source: Source) -> bool {
        // SAFETY: a live source.
        unsafe { obs_source_audio_render_steps_has_audio_mix(source.0) }
    }
    fn is_submix(&self, source: Source) -> bool {
        // SAFETY: a live source.
        unsafe { obs_source_audio_render_steps_is_submix(source.0) }
    }
    fn lock(&self, source: Source) {
        // SAFETY: a live source.
        unsafe { obs_source_audio_render_steps_lock(source.0) }
    }
    fn unlock(&self, source: Source) {
        // SAFETY: a live source whose mutex this thread holds.
        unsafe { obs_source_audio_render_steps_unlock(source.0) }
    }
    fn set_audio_pending(&self, source: Source, pending: bool) {
        // SAFETY: a live source.
        unsafe { obs_source_audio_render_steps_set_audio_pending(source.0, pending) }
    }
    fn audio_ts(&self, source: Source) -> u64 {
        // SAFETY: a live source; audio_buf_mutex held.
        unsafe { obs_source_audio_render_steps_audio_ts(source.0) }
    }
    fn set_audio_ts(&self, source: Source, ts: u64) {
        // SAFETY: a live source; audio_buf_mutex held.
        unsafe { obs_source_audio_render_steps_set_audio_ts(source.0, ts) }
    }
    fn audio_mixers(&self, source: Source) -> u32 {
        // SAFETY: a live source; read without a lock, as in the C.
        unsafe { obs_source_audio_render_steps_audio_mixers(source.0) }
    }
    fn input_size(&self, source: Source) -> usize {
        // SAFETY: a live source; audio_buf_mutex held.
        unsafe { obs_source_audio_render_steps_input_size(source.0) }
    }
    fn new_mix(&self) -> AudioMix {
        AudioMix {
            output: [NO_PLANES; MAX_AUDIO_MIXES],
        }
    }
    fn point_output(&self, source: Source, data: &mut AudioMix, mix: usize, channel: usize) {
        if let Some(slot) = data
            .output
            .get_mut(mix)
            .and_then(|planes| planes.data.get_mut(channel))
        {
            // SAFETY: a live source; mix and channel in range.
            *slot = unsafe { obs_source_audio_render_steps_output_buf(source.0, mix, channel) };
        }
    }
    fn clear_output(&self, source: Source, mix: usize, bytes: usize) {
        // SAFETY: a live source with its output buffers; the C's count.
        unsafe { obs_source_audio_render_steps_clear_output(source.0, mix, bytes) }
    }
    fn audio_render(
        &self,
        source: Source,
        data: &mut AudioMix,
        mixers: u32,
        channels: usize,
        sample_rate: usize,
    ) -> (bool, u64) {
        let mut ts = 0_u64;
        // SAFETY: a live source with an audio_render callback and data; the
        // buffers and ts outlive the call.
        let success = unsafe {
            obs_source_audio_render_steps_audio_render(
                source.0,
                &raw mut ts,
                core::ptr::from_mut(data),
                mixers,
                channels,
                sample_rate,
            )
        };
        (success, ts)
    }
    fn apply_volume(&self, source: Source, mixers: u32, channels: usize, sample_rate: usize) {
        // SAFETY: a live source with its output buffers; audio_buf_mutex
        // held.
        unsafe {
            obs_source_audio_render_steps_apply_volume(source.0, mixers, channels, sample_rate)
        }
    }
    fn new_planes(&self) -> AudioOutputData {
        NO_PLANES
    }
    fn point_plane(&self, source: Source, data: &mut AudioOutputData, channel: usize) {
        if let Some(slot) = data.data.get_mut(channel) {
            // SAFETY: a live source; channel in range.
            *slot = unsafe { obs_source_audio_render_steps_mix_buf(source.0, channel) };
        }
    }
    fn clear_mix_buffer(&self, source: Source, bytes: usize) {
        // SAFETY: a live source with its mix buffer; the C's count.
        unsafe { obs_source_audio_render_steps_clear_mix_buf(source.0, bytes) }
    }
    fn audio_mix(
        &self,
        source: Source,
        data: &mut AudioOutputData,
        channels: usize,
        sample_rate: usize,
    ) -> (bool, u64) {
        let mut ts = 0_u64;
        // SAFETY: a live source with an audio_mix callback; the planes and
        // ts outlive the call.
        let success = unsafe {
            obs_source_audio_render_steps_audio_mix(
                source.0,
                &raw mut ts,
                core::ptr::from_mut(data),
                channels,
                sample_rate,
            )
        };
        (success, ts)
    }
    fn output_audio(
        &self,
        source: Source,
        data: &AudioOutputData,
        channels: usize,
        sample_rate: usize,
        ts: u64,
    ) {
        // SAFETY: a live source; the planes as the callback left them.
        unsafe {
            obs_source_audio_render_steps_output_audio(
                source.0,
                core::ptr::from_ref(data),
                channels,
                sample_rate,
                ts,
            );
        }
    }
    fn peek_input(&self, source: Source, channel: usize, size: usize) {
        // SAFETY: a live source with its output buffers; the input holds at
        // least `size` bytes (the tick checked channel 0, as the C does).
        unsafe { obs_source_audio_render_steps_peek_input(source.0, channel, size) }
    }
    fn copy_output(&self, source: Source, mix: usize, channel: usize, size: usize) {
        // SAFETY: a live source with its output buffers; the C's count.
        unsafe { obs_source_audio_render_steps_copy_output(source.0, mix, channel, size) }
    }
}

/// `obs_source_audio_render(source, mixers, channels, sample_rate, size)`.
///
/// # Safety
/// `source` is a live source, `channels` at most `MAX_AUDIO_CHANNELS` and
/// `size` at most `AUDIO_OUTPUT_FRAMES * sizeof(float)`, as the audio mix
/// calls it.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_source_audio_render(
    source: *mut c_void,
    mixers: u32,
    channels: usize,
    sample_rate: usize,
    size: usize,
) {
    audio_render_steps::audio_render(&Libobs, Source(source), mixers, channels, sample_rate, size);
}
