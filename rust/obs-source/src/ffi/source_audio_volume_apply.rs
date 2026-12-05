//! C ABI for `libobs/obs-source-audio-volume-apply.c.h`:
//! `obs_source_apply_audio_volume()` (`apply_audio_volume()` before), the
//! volume and queued audio actions `custom_audio_render()` and
//! `process_audio_source_tick()` apply on the audio mix thread with
//! `audio_buf_mutex` held, declared in `obs-internal.h` without `EXPORT`,
//! so the shim stays hidden (`rust-hidden.d`).
//!
//! Runs the safe core ([`crate::audio_volume_apply`]) over the C-owned
//! source: the queue, its mutex, `audio_ts`, `audio_mixers`, whether a
//! custom `audio_render` is the caller, the four fields an action sets, the
//! memsets and the output buffers are one access each through the adapters of
//! `obs-source-audio-volume-apply-fields.c.h`. `get_source_volume()` is the
//! Rust export of [`super::source_muted_volume`] and the multiplies the shims
//! of [`super::source_volume_mul`], called as the C called them. Like the C,
//! nothing checks the source: the callers pass a live one with its output
//! buffers.
//!
//! Intentional difference (#3194): a clear on the tick path memsets only the
//! mixes in both `audio_mixers` and the tick's `mixers`, the sample count
//! `AUDIO_OUTPUT_FRAMES * channels` of each, because
//! `process_audio_source_tick()` left every other mix zero and the mix add
//! reads only tick mixes. A custom render keeps the full-buffer clear. The C
//! reference keeps the full clear for both; Tier 3 models the tick's buffer.

use core::ffi::{c_int, c_void};

use super::{source_muted_volume, source_volume_mul};
use crate::audio_volume_apply::{self, Action, ActionKind, FRAMES, Host};

unsafe extern "C" {
    fn obs_source_audio_volume_apply_lock(source: *mut c_void);
    fn obs_source_audio_volume_apply_unlock(source: *mut c_void);
    fn obs_source_audio_volume_apply_action_count(source: *const c_void) -> usize;
    fn obs_source_audio_volume_apply_action_timestamp(source: *const c_void, index: usize) -> u64;
    fn obs_source_audio_volume_apply_action_type(source: *const c_void, index: usize) -> c_int;
    fn obs_source_audio_volume_apply_action_vol(source: *const c_void, index: usize) -> f32;
    fn obs_source_audio_volume_apply_action_set(source: *const c_void, index: usize) -> bool;
    fn obs_source_audio_volume_apply_erase_action(source: *mut c_void, index: usize);
    fn obs_source_audio_volume_apply_audio_ts(source: *const c_void) -> u64;
    fn obs_source_audio_volume_apply_audio_mixers(source: *const c_void) -> u32;
    fn obs_source_audio_volume_apply_has_audio_render(source: *const c_void) -> bool;
    fn obs_source_audio_volume_apply_set_volume(source: *mut c_void, volume: f32);
    fn obs_source_audio_volume_apply_set_muted(source: *mut c_void, muted: bool);
    fn obs_source_audio_volume_apply_set_push_to_talk_pressed(source: *mut c_void, pressed: bool);
    fn obs_source_audio_volume_apply_set_push_to_mute_pressed(source: *mut c_void, pressed: bool);
    fn obs_source_audio_volume_apply_clear(source: *mut c_void);
    fn obs_source_audio_volume_apply_clear_mix(source: *mut c_void, mix: usize, samples: usize);
    fn obs_source_audio_volume_apply_output(
        source: *mut c_void,
        mix: usize,
        channel: usize,
    ) -> *mut f32;
}

/// `enum audio_action_type`'s values (checked in the adapters).
const AUDIO_ACTION_VOL: c_int = 0;
const AUDIO_ACTION_MUTE: c_int = 1;
const AUDIO_ACTION_PTT: c_int = 2;
const AUDIO_ACTION_PTM: c_int = 3;

/// The caller's live source.
#[derive(Clone, Copy)]
struct Source(*mut c_void);

/// The live libobs source the caller hands over.
struct Libobs;

// SAFETY (every method): `source` is the caller's live, non-null source
// with its output buffers; the queue methods run with the mutex held and an
// index below the count, as the core calls them.
impl Host for Libobs {
    type Source = Source;
    fn lock_actions(&self, source: Source) {
        // SAFETY: a live source.
        unsafe { obs_source_audio_volume_apply_lock(source.0) }
    }
    fn unlock_actions(&self, source: Source) {
        // SAFETY: a live source whose mutex this thread holds.
        unsafe { obs_source_audio_volume_apply_unlock(source.0) }
    }
    fn action_count(&self, source: Source) -> usize {
        // SAFETY: a live source, the mutex held.
        unsafe { obs_source_audio_volume_apply_action_count(source.0) }
    }
    fn action(&self, source: Source, index: usize) -> Action {
        // SAFETY: a live source, the mutex held, `index` below the count;
        // each union member is read only for the types that read it.
        unsafe {
            let timestamp = obs_source_audio_volume_apply_action_timestamp(source.0, index);
            let kind = match obs_source_audio_volume_apply_action_type(source.0, index) {
                AUDIO_ACTION_VOL => {
                    ActionKind::Volume(obs_source_audio_volume_apply_action_vol(source.0, index))
                }
                AUDIO_ACTION_MUTE => {
                    ActionKind::Mute(obs_source_audio_volume_apply_action_set(source.0, index))
                }
                AUDIO_ACTION_PTT => ActionKind::PushToTalk(
                    obs_source_audio_volume_apply_action_set(source.0, index),
                ),
                AUDIO_ACTION_PTM => ActionKind::PushToMute(
                    obs_source_audio_volume_apply_action_set(source.0, index),
                ),
                _ => ActionKind::Other,
            };
            Action { timestamp, kind }
        }
    }
    fn erase_action(&self, source: Source, index: usize) {
        // SAFETY: a live source, the mutex held, `index` below the count.
        unsafe { obs_source_audio_volume_apply_erase_action(source.0, index) }
    }
    fn audio_ts(&self, source: Source) -> u64 {
        // SAFETY: a live source; the caller holds audio_buf_mutex.
        unsafe { obs_source_audio_volume_apply_audio_ts(source.0) }
    }
    fn audio_mixers(&self, source: Source) -> u32 {
        // SAFETY: a live source; read without a lock, as in the C.
        unsafe { obs_source_audio_volume_apply_audio_mixers(source.0) }
    }
    fn has_audio_render(&self, source: Source) -> bool {
        // SAFETY: a live source; the callback pointer is read only.
        unsafe { obs_source_audio_volume_apply_has_audio_render(source.0) }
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
    fn clear_output_mix(&self, source: Source, mix: usize, samples: usize) {
        // SAFETY: a live source with its output buffers; `mix` is below
        // MAX_AUDIO_MIXES and `samples` (AUDIO_OUTPUT_FRAMES * channels)
        // stays inside that mix's MAX_AUDIO_CHANNELS planes.
        unsafe { obs_source_audio_volume_apply_clear_mix(source.0, mix, samples) }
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
