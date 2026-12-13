//! Safe core of `libobs/obs-encoder-pause-check.c.h`: `pause_reset()`,
//! `video_pause_check()` and `audio_pause_check()`, the pause checks every
//! video frame and audio buffer of a pausing encoder or raw output goes
//! through, with their static helpers `video_pause_check_internal()`,
//! `pause_audio()`, `unpause_audio()` and `audio_pause_check_internal()`.
//!
//! Each takes the pause record's mutex once and releases it once. Inside the
//! lock, the record (`struct pause_data`) and the audio buffer
//! (`struct audio_data`) are read and written through [`Record`] and
//! [`Buffer`], so the core never sees either layout or the pthread mutex:
//! the C shims answer them with the private adapters of
//! `libobs/obs-encoder-pause-check-fields.c.h`. The decisions are the ones
//! already ported in [`crate::encoder_pause`], asked where the C asked
//! them, and the two conversions are `audio_frames_to_ns()` and
//! `ns_to_audio_frames()` of `media-io/audio-io.h`, both
//! [`obs_util::util_uint64::mul_div64`] as in C.
//!
//! - [`reset`]: the four times of the record are cleared.
//! - [`video_check`]: `last_video_ts` is stored; with a pause on, a frame
//!   that ends it clears `ts_start` and `ts_end` and passes, and a frame at
//!   or after the start is dropped (`true`).
//! - [`audio_check`]: with a pause on, a buffer holding the pause start is
//!   cut there (its frames become those before the start), and one after
//!   the start that holds the end is cut there (each plane up to the first
//!   NULL one advanced by `cut * sample_bytes`, the timestamp set to the
//!   pause start, the frames to those left) and ends the pause; a buffer
//!   after a pause that already ended ends it and passes; a buffer with no
//!   frame left, or one wholly inside the pause, is dropped (`true`). On
//!   every path `ts_offset` is then taken off the buffer's timestamp.
//!
//! The sums, differences and the plane advance wrap as the C's `uint64_t`
//! maths does. A sample rate of 0 still traps in `audio_frames_to_ns()`:
//! [`mul_div64`](obs_util::util_uint64::mul_div64) panics on it, which aborts
//! across the `extern "C"` shim as the C's divide by zero does. No
//! intentional differences: those of the decisions live in
//! [`crate::encoder_pause`].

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

use crate::encoder_pause::{self as decide, AudioPaused, AudioStart};
use obs_util::util_uint64::mul_div64;

/// `MAX_AV_PLANES` of `media-io/media-io-defs.h`: the planes of a
/// `struct audio_data`.
pub const MAX_AV_PLANES: usize = 8;

/// Nanoseconds per second, the other factor of both conversions.
const NS_PER_SEC: u64 = 1_000_000_000;

/// A pause record (`struct pause_data`) as the checks see it: its mutex and
/// its four times. Every read and write happens between [`Record::lock`]
/// and [`Record::unlock`].
pub trait Record {
    /// `pthread_mutex_lock(&pause->mutex)`.
    fn lock(&mut self);
    /// `pthread_mutex_unlock(&pause->mutex)`.
    fn unlock(&mut self);
    /// Write `pause->last_video_ts`.
    fn set_last_video_ts(&mut self, ts: u64);
    /// Read `pause->ts_start` (0: no pause is on).
    fn ts_start(&mut self) -> u64;
    /// Write `pause->ts_start`.
    fn set_ts_start(&mut self, ts: u64);
    /// Read `pause->ts_end` (0 until the pause ends).
    fn ts_end(&mut self) -> u64;
    /// Write `pause->ts_end`.
    fn set_ts_end(&mut self, ts: u64);
    /// Read `pause->ts_offset`.
    fn ts_offset(&mut self) -> u64;
    /// Write `pause->ts_offset`.
    fn set_ts_offset(&mut self, ts: u64);
}

/// An audio buffer (`struct audio_data`) as [`audio_check`] sees it.
pub trait Buffer {
    /// Read `data->frames`.
    fn frames(&mut self) -> u32;
    /// Write `data->frames`.
    fn set_frames(&mut self, frames: u32);
    /// Read `data->timestamp`.
    fn timestamp(&mut self) -> u64;
    /// Write `data->timestamp`.
    fn set_timestamp(&mut self, ts: u64);
    /// Whether `data->data[plane]` is not NULL (`plane` below
    /// [`MAX_AV_PLANES`]).
    fn has_plane(&mut self, plane: usize) -> bool;
    /// `data->data[plane] += bytes` (`plane` below [`MAX_AV_PLANES`]).
    fn advance_plane(&mut self, plane: usize, bytes: u64);
}

/// `pause_reset()`: under the lock, `last_video_ts`, `ts_start`, `ts_end`
/// and `ts_offset` become 0, in that order.
pub fn reset<R: Record + ?Sized>(pause: &mut R) {
    pause.lock();
    pause.set_last_video_ts(0);
    pause.set_ts_start(0);
    pause.set_ts_end(0);
    pause.set_ts_offset(0);
    pause.unlock();
}

/// `video_pause_check()`: whether the frame stamped `timestamp` is dropped.
pub fn video_check<R: Record + ?Sized>(pause: &mut R, timestamp: u64) -> bool {
    pause.lock();
    let ignore_frame = video_check_internal(pause, timestamp);
    pause.unlock();
    ignore_frame
}

/// `video_pause_check_internal()`.
fn video_check_internal<R: Record + ?Sized>(pause: &mut R, ts: u64) -> bool {
    pause.set_last_video_ts(ts);
    if decide::off(pause.ts_start()) {
        return false;
    }

    if decide::video_end(pause.ts_end(), ts) {
        pause.set_ts_start(0);
        pause.set_ts_end(0);
    } else if decide::video_drop(pause.ts_start(), ts) {
        return true;
    }

    false
}

/// `audio_pause_check()`: whether the buffer is dropped; the buffer is cut
/// and the record updated as the module docs say, and `ts_offset` is taken
/// off the buffer's timestamp in every case.
///
/// # Panics
///
/// If `sample_rate` is 0 and a pause is on, as the C traps there.
pub fn audio_check<R: Record + ?Sized, B: Buffer + ?Sized>(
    pause: &mut R,
    data: &mut B,
    sample_rate: usize,
    sample_bytes: usize,
) -> bool {
    pause.lock();
    let ignore_audio = audio_check_internal(pause, data, widen(sample_rate), widen(sample_bytes));
    let timestamp = data.timestamp().wrapping_sub(pause.ts_offset());
    data.set_timestamp(timestamp);
    pause.unlock();
    ignore_audio
}

/// `audio_pause_check_internal()`.
fn audio_check_internal<R: Record + ?Sized, B: Buffer + ?Sized>(
    pause: &mut R,
    data: &mut B,
    sample_rate: u64,
    sample_bytes: u64,
) -> bool {
    if decide::off(pause.ts_start()) {
        return false;
    }

    let duration = audio_frames_to_ns(sample_rate, u64::from(data.frames()));
    let end_ts = decide::audio_end(data.timestamp(), duration);

    match decide::audio_start(pause.ts_start(), data.timestamp(), end_ts) {
        AudioStart::Inside => {
            pause_audio(pause, data, sample_rate);
            decide::audio_drop(data.frames())
        }
        AudioStart::Before => {
            match decide::audio_paused(pause.ts_end(), data.timestamp(), end_ts) {
                AudioPaused::Unpause => {
                    unpause_audio(pause, data, sample_rate, sample_bytes);
                    decide::audio_drop(data.frames())
                }
                AudioPaused::Resume => {
                    pause.set_ts_start(0);
                    pause.set_ts_end(0);
                    decide::audio_drop(data.frames())
                }
                AudioPaused::Drop => true,
            }
        }
        AudioStart::After => false,
    }
}

/// `pause_audio()`: the buffer keeps the frames before the pause start.
fn pause_audio<R: Record + ?Sized, B: Buffer + ?Sized>(
    pause: &mut R,
    data: &mut B,
    sample_rate: u64,
) {
    let cut_ns = decide::audio_cut_ns(pause.ts_start(), data.timestamp());
    let cut_frames = ns_to_audio_frames(sample_rate, cut_ns);
    data.set_frames(decide::audio_kept(cut_frames));
}

/// `unpause_audio()`: the buffer keeps the frames from the pause end, each
/// plane up to the first NULL one advanced past the cut, and the pause ends.
fn unpause_audio<R: Record + ?Sized, B: Buffer + ?Sized>(
    pause: &mut R,
    data: &mut B,
    sample_rate: u64,
    sample_bytes: u64,
) {
    let cut_ns = decide::audio_cut_ns(pause.ts_end(), data.timestamp());
    let cut_frames = ns_to_audio_frames(sample_rate, cut_ns);

    let bytes = cut_frames.wrapping_mul(sample_bytes);
    for plane in 0..MAX_AV_PLANES {
        if !data.has_plane(plane) {
            break;
        }
        data.advance_plane(plane, bytes);
    }

    data.set_timestamp(pause.ts_start());
    let frames = decide::audio_left(data.frames(), cut_frames);
    data.set_frames(frames);
    pause.set_ts_start(0);
    pause.set_ts_end(0);
}

/// `audio_frames_to_ns()`: `util_mul_div64(frames, 1000000000, sample_rate)`.
fn audio_frames_to_ns(sample_rate: u64, frames: u64) -> u64 {
    mul_div64(frames, NS_PER_SEC, sample_rate)
}

/// `ns_to_audio_frames()`: `util_mul_div64(ns, sample_rate, 1000000000)`.
fn ns_to_audio_frames(sample_rate: u64, ns: u64) -> u64 {
    mul_div64(ns, sample_rate, NS_PER_SEC)
}

/// A `size_t` as the `uint64_t` the C converts it to (lossless on every
/// supported target).
fn widen(value: usize) -> u64 {
    u64::try_from(value).unwrap_or(u64::MAX)
}
