//! Safe core of `libobs/obs-source-audio-render-steps.c.h`: what the audio
//! mix thread calls for each source on every tick, the hidden
//! `obs_source_audio_render()` (declared in `obs-internal.h` without
//! `EXPORT`) and its three steps.
//!
//! - [`audio_render`]: the output buffer, then `info.audio_render`, then
//!   `context.data`, each read only where the checks before reached it (the
//!   audio thread can render a source whose `context.data` is not set yet,
//!   432017b2c), into [`crate::audio_render_plan::route`]: pending sets
//!   `audio_pending`; a custom render runs [`custom_audio_render`]; the
//!   tick runs [`audio_submix`] when `info.audio_mix` is set, then
//!   [`process_audio_source_tick`].
//! - [`custom_audio_render`]: per mix, the callback's buffers pointed at the
//!   output buffers and the mix cleared before when the plan says
//!   (`audio_mixers` read once per mix); the plugin's `audio_render`
//!   outside the lock; then under `audio_buf_mutex` `audio_ts` and
//!   `audio_pending`, an early return when pending or unmixed (`audio_ts`
//!   read again only then), the clears after for the tick's mixes, and
//!   `obs_source_apply_audio_volume()`.
//! - [`audio_submix`]: the callback's planes pointed at the mix buffer, the
//!   mix buffer cleared, the plugin's `audio_mix`, and on success the
//!   planes (as the callback left them) handed to `obs_source_output_audio()`
//!   with the tick's rate, frames, layout and timestamp.
//! - [`process_audio_source_tick`]: the submix flag, then under
//!   `audio_buf_mutex` pending when `audio_ts` is unset or the input is
//!   short (the input size read only with a timestamp); otherwise each
//!   channel's input peeked into mix 0, mixes 1 to 5 copied or cleared
//!   (`audio_mixers` once per mix), then either the stop of a submix source
//!   or the main mix's clear and the volume.
//!
//! Every decision is [`crate::audio_render_plan`]. The fields, the lock, the
//! deques, the memsets and memcpys, the callbacks,
//! `obs_source_apply_audio_volume()` and `obs_source_output_audio()` stay C,
//! reached through the [`Host`] trait one access at a time. Byte counts
//! wrap as the C's `size_t` does.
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

use crate::audio_render_plan::{self as plan, Route};

/// `MAX_AUDIO_MIXES`.
pub const MAX_AUDIO_MIXES: usize = plan::MAX_AUDIO_MIXES;

/// `sizeof(float) * AUDIO_OUTPUT_FRAMES`: one channel of one tick, in bytes.
pub const CHANNEL_BYTES: usize = 4 * 1024;

/// The source's fields, lock, buffers and callbacks the steps use, in the
/// C's terms.
pub trait Host {
    /// A live, non-null source.
    type Source: Copy;
    /// A `struct obs_source_audio_mix`: the custom render's buffers.
    type Mix;
    /// A `struct audio_output_data`: the submix's planes.
    type Planes;
    /// `audio_buf_mutex`, held: the fields it guards are read and written
    /// through it, and dropping it is
    /// `pthread_mutex_unlock(&source->audio_buf_mutex)`.
    type Buffers<'a>
    where
        Self: 'a;

    /// `source->audio_output_buf[0][0] != NULL`.
    fn has_output_buffer(&self, source: Self::Source) -> bool;
    /// `source->info.audio_render != NULL`.
    fn has_audio_render(&self, source: Self::Source) -> bool;
    /// `source->context.data != NULL`.
    fn has_context_data(&self, source: Self::Source) -> bool;
    /// `source->info.audio_mix != NULL`.
    fn has_audio_mix(&self, source: Self::Source) -> bool;
    /// `!!(source->info.output_flags & OBS_SOURCE_SUBMIX)`.
    fn is_submix(&self, source: Self::Source) -> bool;
    /// `pthread_mutex_lock(&source->audio_buf_mutex)`.
    fn lock(&self, source: Self::Source) -> Self::Buffers<'_>;
    /// `source->audio_pending = pending`.
    fn set_audio_pending(&self, source: Self::Source, pending: bool);
    /// `source->audio_ts`.
    fn audio_ts(&self, buffers: &Self::Buffers<'_>) -> u64;
    /// `source->audio_ts = ts`.
    fn set_audio_ts(&self, buffers: &Self::Buffers<'_>, ts: u64);
    /// `source->audio_mixers`.
    fn audio_mixers(&self, source: Self::Source) -> u32;
    /// `source->audio_input_buf[0].size`.
    fn input_size(&self, buffers: &Self::Buffers<'_>) -> usize;

    /// The custom render's buffers before they are pointed (the C's
    /// uninitialized local).
    fn new_mix(&self) -> Self::Mix;
    /// Point the active channels of one mix and read its current mixer mask.
    /// A clear can change the mask before the next mix.
    fn snapshot_output(
        &self,
        source: Self::Source,
        data: &mut Self::Mix,
        mix: usize,
        channels: usize,
    ) -> u32;
    /// `memset(source->audio_output_buf[mix][0], 0, bytes)`.
    fn clear_output(&self, source: Self::Source, mix: usize, bytes: usize);
    /// `source->info.audio_render(source->context.data, &ts, data, mixers,
    /// channels, sample_rate)`: its result and `ts`.
    fn audio_render(
        &self,
        source: Self::Source,
        data: &mut Self::Mix,
        mixers: u32,
        channels: usize,
        sample_rate: usize,
    ) -> (bool, u64);
    /// `obs_source_apply_audio_volume(source, mixers, channels,
    /// sample_rate)`.
    fn apply_volume(&self, source: Self::Source, mixers: u32, channels: usize, sample_rate: usize);

    /// The submix's planes before they are pointed (the C's uninitialized
    /// local).
    fn new_planes(&self) -> Self::Planes;
    /// `audio_data.data[channel] = source->audio_mix_buf[channel]`.
    fn point_plane(&self, source: Self::Source, data: &mut Self::Planes, channel: usize);
    /// `memset(source->audio_mix_buf[0], 0, bytes)`.
    fn clear_mix_buffer(&self, source: Self::Source, bytes: usize);
    /// `source->info.audio_mix(source->context.data, &ts, data, channels,
    /// sample_rate)`: its result and `ts`.
    fn audio_mix(
        &self,
        source: Self::Source,
        data: &mut Self::Planes,
        channels: usize,
        sample_rate: usize,
    ) -> (bool, u64);
    /// `obs_source_output_audio(source, &audio)` with `audio.data[i] =
    /// data->data[i]` for each channel, `samples_per_sec = sample_rate`,
    /// `frames = AUDIO_OUTPUT_FRAMES`, `format = AUDIO_FORMAT_FLOAT_PLANAR`,
    /// `speakers = channels` and `timestamp = ts`.
    fn output_audio(
        &self,
        source: Self::Source,
        data: &Self::Planes,
        channels: usize,
        sample_rate: usize,
        ts: u64,
    );

    /// `deque_peek_front(&source->audio_input_buf[channel],
    /// source->audio_output_buf[0][channel], size)`.
    fn peek_input(
        &self,
        source: Self::Source,
        buffers: &Self::Buffers<'_>,
        channel: usize,
        size: usize,
    );
    /// `memcpy(source->audio_output_buf[mix][channel],
    /// source->audio_output_buf[0][channel], size)`.
    fn copy_output(&self, source: Self::Source, mix: usize, channel: usize, size: usize);
}

/// `custom_audio_render(source, mixers, channels, sample_rate)`.
pub fn custom_audio_render<H: Host>(
    host: &H,
    source: H::Source,
    mixers: u32,
    channels: usize,
    sample_rate: usize,
) {
    let mut data = host.new_mix();
    let bytes = CHANNEL_BYTES.wrapping_mul(channels);

    for mix in 0..MAX_AUDIO_MIXES {
        let mask = host.snapshot_output(source, &mut data, mix, channels);
        if plan::custom_clear_before(mask, mixers, mix) {
            host.clear_output(source, mix, bytes);
        }
    }

    let (success, ts) = host.audio_render(source, &mut data, mixers, channels, sample_rate);
    // The callback may render other sources or submit capture audio.
    let buffers = host.lock(source);
    // ts is passed but not used when the callback failed.
    host.set_audio_ts(&buffers, plan::custom_ts(success, ts));
    host.set_audio_pending(source, plan::custom_pending(success));

    if plan::custom_pending(success) || plan::custom_unmixed(host.audio_ts(&buffers), mixers) {
        return;
    }

    for mix in 0..MAX_AUDIO_MIXES {
        if !plan::custom_in_tick(mixers, mix) {
            continue;
        }

        if plan::custom_clear_after(host.audio_mixers(source), mix) {
            host.clear_output(source, mix, bytes);
        }
    }

    host.apply_volume(source, mixers, channels, sample_rate);
}

/// `audio_submix(source, channels, sample_rate)`.
pub fn audio_submix<H: Host>(host: &H, source: H::Source, channels: usize, sample_rate: usize) {
    let mut data = host.new_planes();

    for channel in 0..channels {
        host.point_plane(source, &mut data, channel);
    }

    host.clear_mix_buffer(source, CHANNEL_BYTES.wrapping_mul(channels));

    let (success, ts) = host.audio_mix(source, &mut data, channels, sample_rate);

    if !success {
        return;
    }

    host.output_audio(source, &data, channels, sample_rate, ts);
}

/// `process_audio_source_tick(source, mixers, channels, sample_rate, size)`.
pub fn process_audio_source_tick<H: Host>(
    host: &H,
    source: H::Source,
    mixers: u32,
    channels: usize,
    sample_rate: usize,
    size: usize,
) {
    let submix = host.is_submix(source);
    let bytes = size.wrapping_mul(channels);

    let buffers = host.lock(source);

    // The input size is read only with a timestamp, as the C's `||` does.
    if plan::tick_unset(host.audio_ts(&buffers))
        || plan::tick_short(host.input_size(&buffers), size)
    {
        host.set_audio_pending(source, true);
        return;
    }

    for channel in 0..channels {
        host.peek_input(source, &buffers, channel, size);
    }

    for mix in 1..MAX_AUDIO_MIXES {
        if plan::tick_stop(submix, mix) {
            break;
        }

        if !plan::tick_copy(submix, host.audio_mixers(source), mixers, mix) {
            host.clear_output(source, mix, bytes);
            continue;
        }

        for channel in 0..channels {
            host.copy_output(source, mix, channel, size);
        }
    }

    if !plan::tick_volume(submix) {
        host.set_audio_pending(source, false);
        return;
    }

    if plan::tick_clear_main(host.audio_mixers(source), mixers) {
        host.clear_output(source, 0, bytes);
    }

    host.apply_volume(source, mixers, channels, sample_rate);
    host.set_audio_pending(source, false);
}

/// `obs_source_audio_render(source, mixers, channels, sample_rate, size)`.
pub fn audio_render<H: Host>(
    host: &H,
    source: H::Source,
    mixers: u32,
    channels: usize,
    sample_rate: usize,
    size: usize,
) {
    let has_buffer = host.has_output_buffer(source);
    let custom = has_buffer && host.has_audio_render(source);
    let has_data = custom && host.has_context_data(source);

    match plan::route(has_buffer, custom, has_data) {
        Route::Pending => {
            host.set_audio_pending(source, true);
            return;
        }
        Route::Custom => {
            custom_audio_render(host, source, mixers, channels, sample_rate);
            return;
        }
        Route::Tick => {}
    }

    if host.has_audio_mix(source) {
        audio_submix(host, source, channels, sample_rate);
    }

    process_audio_source_tick(host, source, mixers, channels, sample_rate, size);
}
