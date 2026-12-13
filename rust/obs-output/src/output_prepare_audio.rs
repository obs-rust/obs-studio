//! `prepare_audio()` (`libobs/obs-output-prepare-audio.c.h`, #6729): the
//! raw-audio packet a raw (unencoded) output receives.
//! `default_raw_audio_callback()` calls it for every mix packet before the
//! packet is buffered, cut into blocks and sent to the output.
//!
//! - An output without `OBS_OUTPUT_VIDEO` ([`raw_audio::passthrough`]) takes
//!   the packet as it is.
//! - While `video_start_ts` is unset ([`raw_audio::video_unset`]) it is taken
//!   from `pause.last_video_ts`, written under `pause.mutex`; still unset,
//!   the packet is dropped (false) and `new` is not written.
//! - Otherwise the packet is copied into `new`. One that starts before the
//!   video ([`raw_audio::before_video`]) and ends at or before it
//!   ([`raw_audio::ends_before`] on [`raw_audio_trim::duration`]) is dropped,
//!   with `new` already written; one that ends after it has its front cut:
//!   the timestamp moves to the video start ([`raw_audio::cut_ns`],
//!   [`raw_audio::cut_ts`]), each of the output's `planes` advances by
//!   [`raw_audio::cut_bytes`] of the cut in frames
//!   ([`raw_audio_trim::frames`]), and the frame count shrinks
//!   ([`raw_audio::cut_frames`]). Planes at or past `planes` are untouched.
//!
//! Every field is read through [`PrepareAudioFields`] where and as often as
//! the C reads it: the flags once; `video_start_ts` before the pause fill,
//! again after it, and once for each of the before-video test, the drop test
//! and the cut; `pause.last_video_ts` only while `video_start_ts` is unset,
//! between the lock and the unlock, with the write of `video_start_ts` also
//! under the lock; `sample_rate` once for each of the two conversions;
//! `planes` before each plane and once more to end the loop, and
//! `audio_size` once for each plane advanced. The packet's own timestamp and
//! frames are read from `old` (the C's `old->`) up to the cut, then from
//! `new`.
//!
//! The arithmetic is [`raw_audio`]'s and [`raw_audio_trim`]'s: every sum,
//! difference and product wraps as the C's unsigned arithmetic does, and a
//! plane's address moves with `wrapping_add`. A kept packet's cut is shorter
//! than the packet, so [`raw_audio_trim::frames`] never overflows on the cut
//! path (see that module). No input comes from outside OBS: the packet comes
//! from the audio mix, the fields from libobs and the output plugin's flags.
//! `raw_audio_trim::duration` at a sample rate of 0 keeps its own
//! documented difference (0 here, a division by zero in C); libobs never
//! runs an output at rate 0. `planes` never exceeds [`MAX_AV_PLANES`]
//! (`audio_output_get_planes()`); past it the loop stops at the array's end,
//! where the C would write past `data`.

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

pub use crate::encoder_pause_check::MAX_AV_PLANES;
use crate::{raw_audio, raw_audio_trim};
use core::ptr;

/// `struct audio_data` of `media-io/audio-io.h`. The plane addresses are
/// only moved here, never read through.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AudioData {
    /// `data`.
    pub data: [*mut u8; MAX_AV_PLANES],
    /// `frames`.
    pub frames: u32,
    /// `timestamp`.
    pub timestamp: u64,
}

impl Default for AudioData {
    fn default() -> Self {
        Self {
            data: [ptr::null_mut(); MAX_AV_PLANES],
            frames: 0,
            timestamp: 0,
        }
    }
}

/// The fields of `struct obs_output` that `prepare_audio()` reads and
/// writes, each call one access.
pub trait PrepareAudioFields {
    /// Read `output->info.flags`.
    fn flags(&mut self) -> u32;
    /// Read `output->video_start_ts`.
    fn video_start_ts(&mut self) -> u64;
    /// Write `output->video_start_ts`.
    fn set_video_start_ts(&mut self, ts: u64);
    /// `pthread_mutex_lock(&output->pause.mutex)`.
    fn lock_pause(&mut self);
    /// Read `output->pause.last_video_ts`, under the pause lock.
    fn last_video_ts(&mut self) -> u64;
    /// `pthread_mutex_unlock(&output->pause.mutex)`.
    fn unlock_pause(&mut self);
    /// Read `output->sample_rate`.
    fn sample_rate(&mut self) -> usize;
    /// Read `output->planes`.
    fn planes(&mut self) -> usize;
    /// Read `output->audio_size`.
    fn audio_size(&mut self) -> usize;
}

/// `prepare_audio(output, old, new)`: whether the output takes the packet,
/// with the packet it takes in `new`.
pub fn prepare_audio<F: PrepareAudioFields + ?Sized>(
    output: &mut F,
    old: &AudioData,
    new: &mut AudioData,
) -> bool {
    if raw_audio::passthrough(output.flags()) {
        *new = *old;
        return true;
    }

    if raw_audio::video_unset(output.video_start_ts()) {
        output.lock_pause();
        let last_video_ts = output.last_video_ts();
        output.set_video_start_ts(last_video_ts);
        output.unlock_pause();
    }

    if raw_audio::video_unset(output.video_start_ts()) {
        return false;
    }

    *new = *old;

    if raw_audio::before_video(old.timestamp, output.video_start_ts()) {
        let duration = raw_audio_trim::duration(old.frames, output.sample_rate());

        if raw_audio::ends_before(old.timestamp, duration, output.video_start_ts()) {
            return false;
        }

        let cut_ns = raw_audio::cut_ns(output.video_start_ts(), old.timestamp);
        new.timestamp = raw_audio::cut_ts(new.timestamp, cut_ns);

        let cut_frames = raw_audio_trim::frames(cut_ns, output.sample_rate());

        // `for (size_t i = 0; i < output->planes; i++)`: `planes` is read
        // before each plane and once more to end the loop.
        let mut i: usize = 0;
        while i < output.planes() {
            let Some(plane) = new.data.get_mut(i) else {
                break;
            };
            let bytes = raw_audio::cut_bytes(output.audio_size(), cut_frames);
            *plane = plane.wrapping_add(bytes);
            i = i.wrapping_add(1);
        }
        new.frames = raw_audio::cut_frames(new.frames, cut_frames);
    }

    true
}
