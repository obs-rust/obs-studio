//! C ABI for `libobs/obs-source-audio-volume-apply.c.h`:
//! `obs_source_apply_audio_volume()` (`apply_audio_volume()` before), the
//! volume and queued audio actions `custom_audio_render()` and
//! `process_audio_source_tick()` apply on the audio mix thread with
//! `audio_buf_mutex` held, declared in `obs-internal.h` without `EXPORT`,
//! so the shim stays hidden (`rust-hidden.d`).
//!
//! Runs the safe core ([`crate::audio_volume_apply`]) over the C-owned
//! source: `audio_mixers`, the four fields an action sets, the memset and the
//! output buffers are one access each through the adapters of
//! `obs-source-audio-volume-apply-fields.c.h`. The queue and `audio_ts` go
//! through their owners in obs-core.
//! `get_source_volume()` is the Rust export of
//! [`super::source_muted_volume`] and the multiplies the shims of
//! [`super::source_volume_mul`], called as the C called them. Like the C,
//! nothing checks the source: the callers pass a live one with its output
//! buffers.
//!
//! No intentional differences from C.

use core::ffi::c_void;
use core::ptr::NonNull;
use obs_core::ffi::source_audio_actions::AudioActions;
use obs_core::ffi::source_audio_buffers::AudioBuffers;

use super::{source_muted_volume, source_volume_mul};
use crate::audio_volume_apply::{self, Action, FRAMES, Host, Queue};

unsafe extern "C" {
    fn obs_source_audio_volume_apply_audio_mixers(source: *const c_void) -> u32;
    fn obs_source_audio_volume_apply_set_volume(source: *mut c_void, volume: f32);
    fn obs_source_audio_volume_apply_set_muted(source: *mut c_void, muted: bool);
    fn obs_source_audio_volume_apply_set_push_to_talk_pressed(source: *mut c_void, pressed: bool);
    fn obs_source_audio_volume_apply_set_push_to_mute_pressed(source: *mut c_void, pressed: bool);
    fn obs_source_audio_volume_apply_clear(source: *mut c_void);
    fn obs_source_audio_volume_apply_output(
        source: *mut c_void,
        mix: usize,
        channel: usize,
    ) -> *mut f32;
}

impl Queue for AudioActions {
    fn first(&self) -> Option<Action> {
        self.first()
    }
    fn pop_first(&self) {
        self.pop_first();
    }
}

/// The caller's live source.
#[derive(Clone, Copy)]
struct Source(*mut c_void);

/// The live libobs source the caller hands over.
struct Libobs;

// SAFETY (every method): `source` is the caller's live, non-null source
// with its output buffers.
impl Host for Libobs {
    type Source = Source;
    type Queue<'a> = AudioActions;
    fn lock_actions(&self, source: Source) -> AudioActions {
        // SAFETY: a live, non-null source that outlives the value; the audio
        // thread does not hold its audio_actions_mutex.
        unsafe { AudioActions::lock(NonNull::new_unchecked(source.0)) }
    }
    fn audio_ts(&self, source: Source) -> u64 {
        // SAFETY: a live, non-null source; the caller holds audio_buf_mutex.
        unsafe { AudioBuffers::held(NonNull::new_unchecked(source.0)) }.audio_ts()
    }
    fn audio_mixers(&self, source: Source) -> u32 {
        // SAFETY: a live source; read without a lock, as in the C.
        unsafe { obs_source_audio_volume_apply_audio_mixers(source.0) }
    }
    fn source_volume(&self, source: Source, os_time: u64) -> f32 {
        // SAFETY: a live source.
        unsafe { source_muted_volume::get_source_volume(source.0, os_time) }
    }
    fn set_volume(&self, source: Source, volume: f32) {
        // SAFETY: a live source; only the mix thread writes it.
        unsafe { obs_source_audio_volume_apply_set_volume(source.0, volume) }
    }
    fn set_muted(&self, source: Source, muted: bool) {
        // SAFETY: a live source; only the mix thread writes it.
        unsafe { obs_source_audio_volume_apply_set_muted(source.0, muted) }
    }
    fn set_push_to_talk_pressed(&self, source: Source, pressed: bool) {
        // SAFETY: a live source; only the mix thread writes it.
        unsafe { obs_source_audio_volume_apply_set_push_to_talk_pressed(source.0, pressed) }
    }
    fn set_push_to_mute_pressed(&self, source: Source, pressed: bool) {
        // SAFETY: a live source; only the mix thread writes it.
        unsafe { obs_source_audio_volume_apply_set_push_to_mute_pressed(source.0, pressed) }
    }
    fn clear_output(&self, source: Source) {
        // SAFETY: a live source with its output buffers.
        unsafe { obs_source_audio_volume_apply_clear(source.0) }
    }
    fn mul_block(&self, source: Source, mix: usize, samples: usize, vol: f32) {
        // SAFETY: a live source with its output buffers; a mix's channels
        // follow each other, so `samples` (AUDIO_OUTPUT_FRAMES * channels,
        // channels at most MAX_AUDIO_CHANNELS) stay in the mix, as in the C.
        unsafe {
            let out = obs_source_audio_volume_apply_output(source.0, mix, 0);
            source_volume_mul::obs_source_volume_mul_block(out, samples, vol);
        }
    }
    fn mul_data(&self, source: Source, mix: usize, channel: usize, vol_data: &[f32; FRAMES]) {
        // SAFETY: a live source with its output buffers; the channel holds
        // AUDIO_OUTPUT_FRAMES samples and does not overlap `vol_data`.
        unsafe {
            let out = obs_source_audio_volume_apply_output(source.0, mix, channel);
            source_volume_mul::obs_source_volume_mul_data(out, vol_data.as_ptr(), FRAMES);
        }
    }
}

/// `obs_source_apply_audio_volume(source, mixers, channels, sample_rate)`.
///
/// # Safety
/// `source` is a live source with its output buffers, `channels` at most
/// `MAX_AUDIO_CHANNELS`, and the caller holds its `audio_buf_mutex`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_source_apply_audio_volume(
    source: *mut c_void,
    mixers: u32,
    channels: usize,
    sample_rate: usize,
) {
    audio_volume_apply::apply_audio_volume(&Libobs, Source(source), mixers, channels, sample_rate);
}
