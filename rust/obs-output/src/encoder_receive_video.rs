//! `receive_video()` (`libobs/obs-encoder-receive-video.c.h`, #6693): the
//! raw-video callback of a non-texture encoder, which `add_connection()`
//! connects to its video output, run once per frame on the video thread.
//!
//! Inside the `receive_video` profiler scope:
//! - a grouped encoder that has not started (`start_ts` 0) waits until the
//!   group's start timestamp is reached ([`audio_start::group_ready`]), read
//!   under the group mutex;
//! - before its first frame (`first_received`), an encoder with paired
//!   encoders waits until every paired encoder still alive has received its
//!   first frame and is not late ([`audio_start::paired_late`]); each is a
//!   strong reference taken from its weak one and released, and the count
//!   is read again before each one;
//! - `video_pause_check()` can drop the frame;
//! - `handle_encoder_group_reconfigure_request()` runs;
//! - the encode frame starts zeroed with the frame's planes; the first frame
//!   stores its timestamp as `start_ts` and then sets `start_ts_set`; the
//!   frame gets `frames = 1` and `pts = cur_pts`;
//! - `do_encode()` gets it with the frame's timestamp, and a successful
//!   encode steps `cur_pts` ([`audio_start::video_pts`]).
//!
//! Every read, write and call goes through [`ReceiveVideo`], so the
//! encoder, its group, the paired references, the pause check, the group
//! reconfigure, the encode and the profiler stay in C.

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

/// A paired encoder's state, as the walk reads it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Paired {
    /// The weak reference gave no encoder: it is skipped.
    Gone,
    /// A strong reference, held until [`ReceiveVideo::paired_release`].
    Alive,
}

/// One video frame of a non-texture encoder, as [`receive_video`] sees it.
pub trait ReceiveVideo {
    /// `profile_start(receive_video_name)`.
    fn profile_start(&mut self);
    /// The frame's `timestamp`.
    fn timestamp(&mut self) -> u64;
    /// Whether the encoder's `encoder_group` is set.
    fn has_group(&mut self) -> bool;
    /// The encoder's `start_ts`.
    fn start_ts(&mut self) -> u64;
    /// Locks the group's mutex.
    fn group_lock(&mut self);
    /// The group's `start_timestamp` (under its mutex).
    fn group_start_timestamp(&mut self) -> u64;
    /// Unlocks the group's mutex.
    fn group_unlock(&mut self);
    /// `os_atomic_load_bool(&encoder->first_received)`.
    fn first_received(&mut self) -> bool;
    /// The encoder's `paired_encoders.num`.
    fn paired_count(&mut self) -> usize;
    /// `obs_weak_encoder_get_encoder()` of paired encoder `index`.
    fn paired_get(&mut self, index: usize) -> Paired;
    /// `os_atomic_load_bool(&paired->first_received)` of the one held.
    fn paired_first_received(&mut self) -> bool;
    /// The held paired encoder's `first_raw_ts`.
    fn paired_first_raw_ts(&mut self) -> u64;
    /// `obs_encoder_release()` of the one held.
    fn paired_release(&mut self);
    /// `video_pause_check(&encoder->pause, timestamp)`: true drops the frame.
    fn pause_check(&mut self, timestamp: u64) -> bool;
    /// `handle_encoder_group_reconfigure_request()`.
    fn group_reconfigure(&mut self);
    /// Zeroes the encode frame and copies the frame's planes (data and line
    /// sizes) into it.
    fn frame_planes(&mut self);
    /// Sets the encoder's `start_ts`.
    fn set_start_ts(&mut self, start_ts: u64);
    /// `os_atomic_set_bool(&encoder->start_ts_set, true)`.
    fn mark_start_ts_set(&mut self);
    /// The encoder's `cur_pts`.
    fn cur_pts(&mut self) -> i64;
    /// Sets the encode frame's `frames` to 1 and its `pts`.
    fn frame_pts(&mut self, pts: i64);
    /// `do_encode()` of the encode frame with the frame's timestamp.
    fn encode(&mut self) -> bool;
    /// The encoder's `timebase_num`.
    fn timebase_num(&mut self) -> u32;
    /// The encoder's `frame_rate_divisor`.
    fn frame_rate_divisor(&mut self) -> u32;
    /// Sets the encoder's `cur_pts`.
    fn set_cur_pts(&mut self, pts: i64);
    /// `profile_end(receive_video_name)`.
    fn profile_end(&mut self);
}

/// `receive_video()`.
#[allow(clippy::todo, clippy::needless_pass_by_ref_mut)]
pub fn receive_video<R: ReceiveVideo>(_video: &mut R) {
    todo!("#6693 GREEN")
}
