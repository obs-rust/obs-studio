//! Which encoders take a GPU frame (`libobs/obs-gpu-encode-accept.c.h`, #7706):
//! `gpu_encode_thread()` asks [`accept`] once for each of a mix's encoders, for
//! every frame. In this order:
//! - an encoder whose encode failed takes no more frames;
//! - a grouped encoder that has not started (`start_ts` 0) waits until the group's
//!   start timestamp is reached ([`audio_start::group_ready`]), read under the group
//!   mutex;
//! - before its first frame (`first_received`), an encoder with paired encoders waits
//!   until every one still alive has received its first frame and is not late
//!   ([`audio_start::paired_late`]); each is a strong reference taken from its weak one
//!   and released. Their count is read once, before everything else;
//! - `video_pause_check()` can drop the frame;
//! - the divisor counter steps and wraps, and only a frame that finds it at 0 is taken
//!   ([`gates`]), so encoders that start together take the same frames;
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
    clippy::todo,
    clippy::unimplemented,
    clippy::unreachable
)]

use crate::encoder_audio_start as audio_start;
use crate::encoder_gpu_gates as gates;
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

/// Whether one of `count` paired encoders holds the first frame back.
fn paired_waits<E: GpuEncodeAccept>(encoder: &mut E, count: usize, timestamp: u64) -> bool {
    (0..count).any(|index| {
        if encoder.paired_get(index) == Paired::Gone {
            return false;
        }
        let first_raw_ts = encoder.paired_first_raw_ts();
        encoder.paired_release();
        first_raw_ts.is_none_or(|first| audio_start::paired_late(first, timestamp))
    })
}

/// The timebase of the packet when the encoder takes the frame stamped `timestamp`,
/// else `None`.
pub fn accept<E: GpuEncodeAccept>(encoder: &mut E, timestamp: u64) -> Option<ts::Timebase> {
    let paired = encoder.paired_count();
    if encoder.failed() {
        return None;
    }

    if encoder.has_group()
        && encoder.start_ts() == 0
        && !audio_start::group_ready(encoder.group_start_timestamp(), timestamp)
    {
        return None;
    }

    if !encoder.first_received() && paired != 0 && paired_waits(encoder, paired, timestamp) {
        return None;
    }

    if encoder.pause_check(timestamp) {
        return None;
    }

    let skip = encoder.counter();
    let next = gates::divisor_inc(skip);
    let wrapped = gates::divisor_wrap(next, encoder.frame_rate_divisor());
    encoder.set_counter(if wrapped { 0 } else { next });
    if gates::divisor_skip(skip) {
        return None;
    }

    encoder.group_reconfigure();
    if encoder.reconfigure_requested() {
        encoder.clear_reconfigure_requested();
        encoder.update();
    }

    if encoder.start_ts() == 0 {
        encoder.set_start_ts(timestamp);
        encoder.mark_start_ts_set();
    }

    Some(ts::timebase(
        encoder.timebase_num(),
        encoder.timebase_den(),
        encoder.frame_rate_divisor(),
    ))
}
