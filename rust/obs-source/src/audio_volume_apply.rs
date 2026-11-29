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
//! Every field, the queue, its mutex, `get_source_volume()`, the memset and
//! the buffers stay C, reached through the [`Host`] trait one access at a
//! time.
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

/// `AUDIO_OUTPUT_FRAMES`: the frames of one tick.
pub const FRAMES: usize = crate::audio_place::FRAMES;

/// `MAX_AUDIO_MIXES`.
pub const MAX_AUDIO_MIXES: usize = crate::volume_apply::MAX_AUDIO_MIXES;

/// What a queued `struct audio_action` does: its `type` and the union
/// member that type reads.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ActionKind {
    /// `AUDIO_ACTION_VOL`: `source->volume = vol`.
    Volume(f32),
    /// `AUDIO_ACTION_MUTE`: `source->muted = set`.
    Mute(bool),
    /// `AUDIO_ACTION_PTT`: `source->push_to_talk_pressed = set`.
    PushToTalk(bool),
    /// `AUDIO_ACTION_PTM`: `source->push_to_mute_pressed = set`.
    PushToMute(bool),
    /// Any other `type`: the C's switch has no case for it.
    Other,
}

/// A copy of one queued `struct audio_action`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Action {
    /// `timestamp`.
    pub timestamp: u64,
    /// `type` and its value.
    pub kind: ActionKind,
}

/// The source's fields, queue and buffers the steps use, in the C's terms.
pub trait Host {
    /// A live, non-null source.
    type Source: Copy;
    /// `pthread_mutex_lock(&source->audio_actions_mutex)`.
    fn lock_actions(&self, source: Self::Source);
    /// `pthread_mutex_unlock(&source->audio_actions_mutex)`.
    fn unlock_actions(&self, source: Self::Source);
    /// `source->audio_actions.num`; the caller holds the mutex.
    fn action_count(&self, source: Self::Source) -> usize;
    /// A copy of `source->audio_actions.array[index]`, `index` below
    /// [`Host::action_count`]; the caller holds the mutex.
    fn action(&self, source: Self::Source, index: usize) -> Action;
    /// `da_erase(source->audio_actions, index)`; the caller holds the mutex.
    fn erase_action(&self, source: Self::Source, index: usize);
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

/// `conv_frames_to_time(sample_rate, AUDIO_OUTPUT_FRAMES)`: the tick's
/// length in nanoseconds, rounded down; 0 for no sample rate.
#[expect(clippy::todo, reason = "RED: the port lands in the next commit")]
#[must_use]
pub fn duration(sample_rate: usize) -> u64 {
    let _ = sample_rate;
    todo!()
}

/// `apply_audio_action(source, action)`.
#[expect(clippy::todo, reason = "RED: the port lands in the next commit")]
pub fn apply_audio_action<H: Host>(host: &H, source: H::Source, action: &Action) {
    let _ = (host, source, action);
    todo!()
}

/// `apply_audio_actions(source, channels, sample_rate)`.
#[expect(clippy::todo, reason = "RED: the port lands in the next commit")]
pub fn apply_audio_actions<H: Host>(
    host: &H,
    source: H::Source,
    channels: usize,
    sample_rate: usize,
) {
    let _ = (host, source, channels, sample_rate);
    todo!()
}

/// `obs_source_apply_audio_volume(source, mixers, channels, sample_rate)`.
#[expect(clippy::todo, reason = "RED: the port lands in the next commit")]
pub fn apply_audio_volume<H: Host>(
    host: &H,
    source: H::Source,
    mixers: u32,
    channels: usize,
    sample_rate: usize,
) {
    let _ = (host, source, mixers, channels, sample_rate);
    todo!()
}
