//! Safe core of `libobs/obs-source-audio-volume-apply.c.h`: the last step of
//! a source's audio render on the audio mix thread, the hidden
//! `obs_source_apply_audio_volume()` (`apply_audio_volume()` before) that
//! `custom_audio_render()` and `process_audio_source_tick()` call with
//! `audio_buf_mutex` held, and `apply_audio_actions()` behind it.
//!
//! - [`apply_audio_volume`]: under `audio_actions_mutex`, a copy of the
//!   first queued action, if any. When one is queued and due in this tick
//!   ([`crate::volume_apply::action_due`] of its timestamp, `audio_ts` and
//!   the tick's [`duration`]), [`apply_audio_actions`] and nothing else.
//!   Otherwise `get_source_volume()` at `audio_ts`, then
//!   [`crate::volume_apply::step`]: skip, clear every mix and channel (one
//!   memset), or multiply each mix [`crate::volume_apply::mixes`] chooses
//!   as one block from its first channel. `audio_mixers` is read once per
//!   mix.
//! - [`apply_audio_actions`]: `get_source_volume()` at `audio_ts`, then
//!   under the mutex, for the front action until one falls past the tick:
//!   its timestamp clamped to `audio_ts` when older
//!   ([`crate::audio_place::older`]), its frame
//!   ([`crate::audio_place::action_frame`]), the stop
//!   ([`crate::audio_place::action_stops`]), its removal from the queue,
//!   [`apply_audio_action`], the volume per frame filled up to its frame
//!   ([`crate::audio_place::fill_end`]) and `get_source_volume()` again at
//!   its timestamp. The rest of the tick takes the last volume, the mutex
//!   is released, and each mix [`crate::audio_place::mix_on`] chooses is
//!   multiplied channel by channel. `audio_ts` is read where the C reads
//!   it: once before the loop, and for each action once for the clamp, again
//!   when the clamp applies, and again for the frame.
//!
//! Every field, `get_source_volume()`, the memset and the buffers stay C,
//! reached through the [`Host`] trait one access at a time. The queue and its
//! mutex are the [`Queue`] of `obs_core::ffi::source_audio_actions`.
//!
//! No intentional differences from C.

#![deny(
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing,
    clippy::as_conversions,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unimplemented,
    clippy::unreachable
)]

use core::num::NonZeroU64;

use crate::audio_place;
use crate::volume_apply::{self, Step};

/// `AUDIO_OUTPUT_FRAMES`: the frames of one tick.
pub const FRAMES: usize = crate::audio_place::FRAMES;

/// `MAX_AUDIO_MIXES`.
pub const MAX_AUDIO_MIXES: usize = crate::volume_apply::MAX_AUDIO_MIXES;

pub use obs_core::ffi::source_audio_actions::{Action, ActionKind};

/// The queue of actions while its mutex is held; dropping it is
/// `pthread_mutex_unlock(&source->audio_actions_mutex)`.
pub trait Queue {
    /// A copy of `source->audio_actions.array[0]`; `None` when it is empty.
    fn first(&self) -> Option<Action>;
    /// `da_erase(source->audio_actions, 0)`.
    fn pop_first(&self);
}

/// The source's fields, queue and buffers the steps use, in the C's terms.
pub trait Host {
    /// A live, non-null source.
    type Source: Copy;
    /// The queue of a source, locked.
    type Queue<'a>: Queue
    where
        Self: 'a;
    /// `pthread_mutex_lock(&source->audio_actions_mutex)`.
    fn lock_actions(&self, source: Self::Source) -> Self::Queue<'_>;
    /// `source->audio_ts`.
    fn audio_ts(&self, source: Self::Source) -> u64;
    /// `source->audio_mixers`.
    fn audio_mixers(&self, source: Self::Source) -> u32;
    /// `get_source_volume(source, os_time)`.
    fn source_volume(&self, source: Self::Source, os_time: u64) -> f32;
    /// `source->volume = volume`.
    fn set_volume(&self, source: Self::Source, volume: f32);
    /// `source->muted = muted`.
    fn set_muted(&self, source: Self::Source, muted: bool);
    /// `source->push_to_talk_pressed = pressed`.
    fn set_push_to_talk_pressed(&self, source: Self::Source, pressed: bool);
    /// `source->push_to_mute_pressed = pressed`.
    fn set_push_to_mute_pressed(&self, source: Self::Source, pressed: bool);
    /// The memset of every mix and channel of `source->audio_output_buf`.
    fn clear_output(&self, source: Self::Source);
    /// `obs_source_volume_mul_block(source->audio_output_buf[mix][0],
    /// samples, vol)`: `multiply_output_audio()`.
    fn mul_block(&self, source: Self::Source, mix: usize, samples: usize, vol: f32);
    /// `obs_source_volume_mul_data(source->audio_output_buf[mix][channel],
    /// vol_data, AUDIO_OUTPUT_FRAMES)`: one channel of `multiply_vol_data()`.
    fn mul_data(&self, source: Self::Source, mix: usize, channel: usize, vol_data: &[f32; FRAMES]);
}

/// `NSEC_PER_SEC` times `AUDIO_OUTPUT_FRAMES`: the numerator of
/// `conv_frames_to_time()` for one tick. It fits, so `util_mul_div64()`'s
/// wide product is this exact value on every platform.
const TICK_NUMERATOR: u64 = 1_024_000_000_000;

/// `conv_frames_to_time(sample_rate, AUDIO_OUTPUT_FRAMES)`: the tick's
/// length in nanoseconds, rounded down; 0 for no sample rate.
#[must_use]
pub fn duration(sample_rate: usize) -> u64 {
    // A `size_t` above `u64::MAX` (none on a supported target) would make
    // the quotient 0 too.
    let rate = u64::try_from(sample_rate).unwrap_or(u64::MAX);
    match NonZeroU64::new(rate) {
        Some(rate) => TICK_NUMERATOR / rate,
        None => 0,
    }
}

/// `apply_audio_action(source, action)`.
pub fn apply_audio_action<H: Host>(host: &H, source: H::Source, action: &Action) {
    match action.kind {
        ActionKind::Volume(vol) => host.set_volume(source, vol),
        ActionKind::Mute(set) => host.set_muted(source, set),
        ActionKind::PushToTalk(set) => host.set_push_to_talk_pressed(source, set),
        ActionKind::PushToMute(set) => host.set_push_to_mute_pressed(source, set),
        ActionKind::Other(_) => {}
    }
}

/// `multiply_vol_data(source, mix, channels, vol_data)`.
fn multiply_vol_data<H: Host>(
    host: &H,
    source: H::Source,
    mix: usize,
    channels: usize,
    vol_data: &[f32; FRAMES],
) {
    for channel in 0..channels {
        host.mul_data(source, mix, channel, vol_data);
    }
}

/// `apply_audio_actions(source, channels, sample_rate)`.
pub fn apply_audio_actions<H: Host>(
    host: &H,
    source: H::Source,
    channels: usize,
    sample_rate: usize,
) {
    let mut vol_data = [0.0_f32; FRAMES];
    let mut cur_vol = host.source_volume(source, host.audio_ts(source));
    let mut frame_num: usize = 0;

    let queue = host.lock_actions(source);

    // The C walks the queue with `i`, but every pass either stops or erases
    // element `i` and steps back (`da_erase(..., i--)`), so `i` stays 0.
    while let Some(action) = queue.first() {
        let mut timestamp = action.timestamp;

        if audio_place::older(timestamp, host.audio_ts(source)) {
            timestamp = host.audio_ts(source);
        }

        let new_frame_num =
            audio_place::action_frame(timestamp, host.audio_ts(source), sample_rate);

        if audio_place::action_stops(new_frame_num) {
            break;
        }

        queue.pop_first();

        apply_audio_action(host, source, &action);

        let fill_end = audio_place::fill_end(frame_num, new_frame_num);
        if let Some(frames) = vol_data.get_mut(frame_num..fill_end) {
            frames.fill(cur_vol);
            frame_num = fill_end;
        }

        cur_vol = host.source_volume(source, timestamp);
    }

    if let Some(frames) = vol_data.get_mut(frame_num..) {
        frames.fill(cur_vol);
    }

    drop(queue);

    // audio_mixers is read once per mix, as in the C.
    for mix in 0..MAX_AUDIO_MIXES {
        if audio_place::mix_on(host.audio_mixers(source), mix) {
            multiply_vol_data(host, source, mix, channels, &vol_data);
        }
    }
}

/// `obs_source_apply_audio_volume(source, mixers, channels, sample_rate)`.
pub fn apply_audio_volume<H: Host>(
    host: &H,
    source: H::Source,
    mixers: u32,
    channels: usize,
    sample_rate: usize,
) {
    let queue = host.lock_actions(source);
    let first = queue.first();
    drop(queue);

    if let Some(action) = first {
        let duration = duration(sample_rate);

        if volume_apply::action_due(action.timestamp, host.audio_ts(source), duration) {
            apply_audio_actions(host, source, channels, sample_rate);
            return;
        }
    }

    let vol = host.source_volume(source, host.audio_ts(source));

    match volume_apply::step(vol, mixers) {
        Step::Skip => return,
        Step::Clear => {
            host.clear_output(source);
            return;
        }
        Step::Multiply => {}
    }

    // multiply_output_audio(): a mix's channel buffers are consecutive, one
    // block of AUDIO_OUTPUT_FRAMES * channels samples from channel 0,
    // wrapping as the C's size_t.
    let samples = FRAMES.wrapping_mul(channels);
    // audio_mixers is read once per mix, as in the C.
    for mix in 0..MAX_AUDIO_MIXES {
        if volume_apply::mixes(host.audio_mixers(source), mixers, mix) {
            host.mul_block(source, mix, samples, vol);
        }
    }
}
