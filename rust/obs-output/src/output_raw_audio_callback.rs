//! `default_raw_audio_callback()` (`libobs/obs-output-raw-audio-callback.c.h`,
//! #6757): the audio callback a raw (unencoded) output gets from
//! `audio_output_connect()` in `hook_data_capture()`, called with each
//! packet of every mix the output is connected to.
//!
//! - Nothing happens while data capture is inactive (`data_active()`).
//! - The packet goes through `prepare_audio()` (#6729) into the local `out`;
//!   a packet it drops (false) returns. So does one the pause check
//!   (`audio_pause_check()` on the output's pause record, sample rate and
//!   sample size, #6502) swallows.
//! - The first kept packet's timestamp becomes `audio_start_ts`
//!   ([`raw_audio::start_unset`]).
//! - Each of the output's `planes` of the packet is pushed onto the mix's
//!   buffer of that plane, [`raw_audio::push_bytes`] bytes.
//! - Then, while plane 0 of the mix holds more than one block
//!   ([`raw_audio::can_pop`] on [`raw_audio::block_bytes`], computed once),
//!   one block of each plane is popped into the output's scratch and `out`
//!   points at it, with [`AUDIO_OUTPUT_FRAMES`] frames and the timestamp
//!   [`raw_audio::block_ts`] of the audio start and the frames delivered so
//!   far, plus `pause.ts_offset` read under `pause.mutex`
//!   ([`raw_audio::paused_ts`]). The frame count then grows by one block
//!   ([`raw_audio::next_frames`]), and the plugin's `raw_audio2` (with the
//!   mix) or, without one, its `raw_audio` gets `out` between
//!   `obs_output_profiler_begin()` and `obs_output_profiler_end()`.
//!
//! Every step goes through [`RawAudioCallbackFields`] where and as often as
//! the C takes it: `audio_start_ts` once to test it and, in each block,
//! once for the timestamp; `audio_size` once for the block size and once
//! for each plane pushed; `planes` before each plane and once more to end
//! each plane loop; plane 0's buffered size once for each loop test;
//! `sample_rate` and `total_audio_frames` once for each block's timestamp
//! and `total_audio_frames` once more for the count; `raw_audio2` tested
//! once per block. `out` keeps whatever the plugin wrote into it between
//! blocks, as the C's local does: each block rewrites only the planes below
//! `planes`, the frames and the timestamp.
//!
//! The arithmetic is [`raw_audio`]'s: every sum and product wraps as the
//! C's unsigned arithmetic does. Nothing comes from outside OBS: the packet
//! comes from the audio mix, the output from libobs. `planes` never exceeds
//! [`MAX_AV_PLANES`] (`audio_output_get_planes()`); past it each plane
//! loop stops at the end of `data`, where the C would read or write past
//! it.

#![deny(
    clippy::arithmetic_side_effects,
    clippy::as_conversions,
    clippy::indexing_slicing,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::todo,
    clippy::unimplemented,
    clippy::unreachable
)]

pub use crate::output_prepare_audio::{AudioData, MAX_AV_PLANES};
use crate::raw_audio;
pub use crate::raw_audio::AUDIO_OUTPUT_FRAMES;

/// The steps of `default_raw_audio_callback()` on one output and one mix,
/// each call one step.
pub trait RawAudioCallbackFields {
    /// `data_active(output)`.
    fn data_active(&mut self) -> bool;
    /// `prepare_audio(output, in, out)`, on the caller's own packet `in`:
    /// false drops it.
    fn prepare_audio(&mut self, out: &mut AudioData) -> bool;
    /// `audio_pause_check(&output->pause, out, output->sample_rate,
    /// output->audio_size)`: true swallows the packet.
    fn pause_check(&mut self, out: &mut AudioData) -> bool;
    /// Read `output->audio_start_ts`.
    fn audio_start_ts(&mut self) -> u64;
    /// Write `output->audio_start_ts`.
    fn set_audio_start_ts(&mut self, ts: u64);
    /// Read `output->audio_size`.
    fn audio_size(&mut self) -> usize;
    /// Read `output->planes`.
    fn planes(&mut self) -> usize;
    /// `deque_push_back(&output->audio_buffer[mix_idx][plane], data, size)`.
    fn push(&mut self, mix_idx: usize, plane: usize, data: *const u8, size: usize);
    /// Read `output->audio_buffer[mix_idx][0].size`.
    fn buffered(&mut self, mix_idx: usize) -> usize;
    /// `deque_pop_front(&output->audio_buffer[mix_idx][plane],
    /// output->audio_data[plane], size)`, giving `output->audio_data[plane]`.
    fn pop(&mut self, mix_idx: usize, plane: usize, size: usize) -> *mut u8;
    /// Read `output->sample_rate`.
    fn sample_rate(&mut self) -> usize;
    /// Read `output->total_audio_frames`.
    fn total_audio_frames(&mut self) -> usize;
    /// Write `output->total_audio_frames`.
    fn set_total_audio_frames(&mut self, frames: usize);
    /// `audio_frames_to_ns(sample_rate, frames)`.
    fn frames_to_ns(&mut self, sample_rate: usize, frames: u64) -> u64;
    /// `pthread_mutex_lock(&output->pause.mutex)`.
    fn lock_pause(&mut self);
    /// Read `output->pause.ts_offset`, under the pause lock.
    fn ts_offset(&mut self) -> u64;
    /// `pthread_mutex_unlock(&output->pause.mutex)`.
    fn unlock_pause(&mut self);
    /// `obs_output_profiler_begin()`.
    fn profiler_begin(&mut self) -> u64;
    /// `obs_output_profiler_end(&output->profiler, start)`.
    fn profiler_end(&mut self, start: u64);
    /// `output->info.raw_audio2 != NULL`.
    fn has_raw_audio2(&mut self) -> bool;
    /// `output->info.raw_audio2(output->context.data, mix_idx, out)`.
    fn raw_audio2(&mut self, mix_idx: usize, out: &mut AudioData);
    /// `output->info.raw_audio(output->context.data, out)`.
    fn raw_audio(&mut self, out: &mut AudioData);
}

/// `usize` to `u64`, as the C's implicit `size_t` to `uint64_t`: lossless
/// on every target libobs builds for.
fn widen(n: usize) -> u64 {
    u64::try_from(n).unwrap_or(u64::MAX)
}

/// `default_raw_audio_callback(output, mix_idx, in)`, with `in` behind
/// [`RawAudioCallbackFields::prepare_audio`], the one step that reads it.
pub fn raw_audio_callback<F: RawAudioCallbackFields + ?Sized>(output: &mut F, mix_idx: usize) {
    if !output.data_active() {
        return;
    }

    let mut out = AudioData::default();
    if !output.prepare_audio(&mut out) {
        return;
    }
    if output.pause_check(&mut out) {
        return;
    }
    if raw_audio::start_unset(output.audio_start_ts()) {
        output.set_audio_start_ts(out.timestamp);
    }

    let frame_size_bytes = raw_audio::block_bytes(output.audio_size());

    let mut i: usize = 0;
    while i < output.planes() {
        let Some(&plane) = out.data.get(i) else {
            break;
        };
        let size = raw_audio::push_bytes(out.frames, output.audio_size());
        output.push(mix_idx, i, plane.cast_const(), size);
        i = i.wrapping_add(1);
    }

    while raw_audio::can_pop(output.buffered(mix_idx), frame_size_bytes) {
        let mut i: usize = 0;
        while i < output.planes() {
            let Some(plane) = out.data.get_mut(i) else {
                break;
            };
            *plane = output.pop(mix_idx, i, frame_size_bytes);
            i = i.wrapping_add(1);
        }

        out.frames = AUDIO_OUTPUT_FRAMES;
        let audio_start_ts = output.audio_start_ts();
        let sample_rate = output.sample_rate();
        let total = widen(output.total_audio_frames());
        let frames_ns = output.frames_to_ns(sample_rate, total);
        out.timestamp = raw_audio::block_ts(audio_start_ts, frames_ns);

        output.lock_pause();
        let ts_offset = output.ts_offset();
        out.timestamp = raw_audio::paused_ts(out.timestamp, ts_offset);
        output.unlock_pause();

        let next = raw_audio::next_frames(output.total_audio_frames());
        output.set_total_audio_frames(next);

        let profiler_start = output.profiler_begin();
        if output.has_raw_audio2() {
            output.raw_audio2(mix_idx, &mut out);
        } else {
            output.raw_audio(&mut out);
        }
        output.profiler_end(profiler_start);
    }
}
