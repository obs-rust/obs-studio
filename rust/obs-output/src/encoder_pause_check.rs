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

/// `MAX_AV_PLANES` of `media-io/media-io-defs.h`: the planes of a
/// `struct audio_data`.
pub const MAX_AV_PLANES: usize = 8;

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

/// `pause_reset()` (RED: not ported yet).
pub fn reset<R: Record + ?Sized>(_pause: &mut R) {
    todo!("pause_reset")
}

/// `video_pause_check()` (RED: not ported yet).
pub fn video_check<R: Record + ?Sized>(_pause: &mut R, _timestamp: u64) -> bool {
    todo!("video_pause_check")
}

/// `audio_pause_check()` (RED: not ported yet).
pub fn audio_check<R: Record + ?Sized, B: Buffer + ?Sized>(
    _pause: &mut R,
    _data: &mut B,
    _sample_rate: usize,
    _sample_bytes: usize,
) -> bool {
    todo!("audio_pause_check")
}
