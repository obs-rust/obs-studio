//! Which encoders take a GPU frame (`libobs/obs-gpu-encode-accept.c.h`, #7706):
//! `gpu_encode_thread()` asks [`accept`] once for each of a mix's encoders, for
//! every frame. In this order:
//! - an encoder whose encode failed takes no more frames;
//! - a grouped encoder that has not started (`start_ts` 0) waits until the group's
//!   start timestamp is reached ([`crate::encoder_audio_start::group_ready`]), read under the group
//!   mutex;
//! - before its first frame (`first_received`), an encoder with paired encoders waits
//!   until every one still alive has received its first frame and is not late
//!   ([`crate::encoder_audio_start::paired_late`]); each is a strong reference taken from its weak one
//!   and released. Their count is read once, before everything else;
//! - `video_pause_check()` can drop the frame;
//! - the divisor counter steps and wraps, and only a frame that finds it at 0 is taken
//!   ([`crate::encoder_gpu_gates`]), so encoders that start together take the same frames;
//! - `handle_encoder_group_reconfigure_request()` runs, and a requested settings update
//!   is cleared and applied;
//! - the first frame stores its timestamp as `start_ts` and then sets `start_ts_set`.
//!
//! An encoder that takes the frame gets its packet's timebase ([`ts::timebase`]).
//! Every read, write and call goes through [`GpuEncodeAccept`].

#![deny(
    clippy::arithmetic_side_effects,
    clippy::as_conversions,
    clippy::indexing_slicing,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unimplemented,
    clippy::unreachable
)]

use crate::encoder_packet_ts as ts;
pub use crate::encoder_receive_video::Paired;

/// One encoder at one frame of the GPU encode thread, as [`accept`] sees it.
pub trait GpuEncodeAccept {
    /// `os_atomic_load_bool(&encoder->gpu_encode_failed)`.
    fn failed(&mut self) -> bool;
    /// Whether the encoder's `encoder_group` is set.
    fn has_group(&mut self) -> bool;
    /// The encoder's `start_ts`.
    fn start_ts(&mut self) -> u64;
    /// The group's `start_timestamp`, read under its mutex.
    fn group_start_timestamp(&mut self) -> u64;
    /// `os_atomic_load_bool(&encoder->first_received)`.
    fn first_received(&mut self) -> bool;
    /// The encoder's `paired_encoders.num`.
    fn paired_count(&mut self) -> usize;
    /// `obs_weak_encoder_get_encoder()` of paired encoder `index`.
    fn paired_get(&mut self, index: usize) -> Paired;
    /// The held paired encoder's `first_raw_ts`, `None` until its `first_received` is
    /// set.
    fn paired_first_raw_ts(&mut self) -> Option<u64>;
    /// `obs_encoder_release()` of the one held.
    fn paired_release(&mut self);
    /// `video_pause_check(&encoder->pause, timestamp)`: true drops the frame.
    fn pause_check(&mut self, timestamp: u64) -> bool;
    /// The encoder's `frame_rate_divisor_counter`.
    fn counter(&mut self) -> u32;
    /// Sets the encoder's `frame_rate_divisor_counter`.
    fn set_counter(&mut self, counter: u32);
    /// The encoder's `frame_rate_divisor`.
    fn frame_rate_divisor(&mut self) -> u32;
    /// `handle_encoder_group_reconfigure_request()`.
    fn group_reconfigure(&mut self);
    /// The encoder's `reconfigure_requested`.
    fn reconfigure_requested(&mut self) -> bool;
    /// Clears the encoder's `reconfigure_requested`.
    fn clear_reconfigure_requested(&mut self);
    /// `info.update()` with the encoder's settings, timed for the source profiler as a
    /// settings update.
    fn update(&mut self);
    /// Sets the encoder's `start_ts`.
    fn set_start_ts(&mut self, start_ts: u64);
    /// `os_atomic_set_bool(&encoder->start_ts_set, true)`.
    fn mark_start_ts_set(&mut self);
    /// The encoder's `timebase_num`.
    fn timebase_num(&mut self) -> u32;
    /// The encoder's `timebase_den`.
    fn timebase_den(&mut self) -> u32;
}

/// The timebase of the packet when the encoder takes the frame stamped `timestamp`,
/// else `None`.
pub fn accept<E: GpuEncodeAccept>(encoder: &mut E, timestamp: u64) -> Option<ts::Timebase> {
    let _ = (encoder, timestamp);
    todo!()
}
