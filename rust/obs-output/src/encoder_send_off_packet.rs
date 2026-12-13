//! `send_off_encoder_packet()` (`libobs/obs-encoder-send-packets.c.h`,
//! #6687): the hand-off of one encoded packet. `do_encode()` and the GPU
//! encode thread (still C) call it after each encode.
//!
//! RED stub: the decisions land in the GREEN commit.

use crate::interleave::PacketTime;

/// `OBS_ENCODER_VIDEO`.
pub const VIDEO: i32 = 1;

/// One packet's hand-off, as [`send_off`] sees it.
pub trait SendOff {
    /// One entry of the encoder's `encoder_packet_times`.
    type Time: PacketTime;
    /// `blog(LOG_ERROR, "Error encoding with encoder '%s'", name)`.
    fn log_encode_error(&mut self);
    /// `full_stop(encoder)`.
    fn full_stop(&mut self);
    /// The encoder's `first_received` (atomic load).
    fn first_received(&mut self) -> bool;
    /// Sets the encoder's `first_received` (atomic store).
    fn set_first_received(&mut self);
    /// The packet's `dts`.
    fn packet_dts(&mut self) -> i64;
    /// The packet's `timebase_den`.
    fn packet_timebase_den(&mut self) -> i32;
    /// The encoder's `offset_usec`.
    fn offset_usec(&mut self) -> i64;
    /// Sets the encoder's `offset_usec`.
    fn set_offset_usec(&mut self, offset_usec: i64);
    /// The encoder's `start_ts`.
    fn start_ts(&mut self) -> u64;
    /// Sets the packet's `dts_usec`.
    fn set_dts_usec(&mut self, dts_usec: i64);
    /// Sets the packet's `sys_dts_usec`.
    fn set_sys_dts_usec(&mut self, sys_dts_usec: i64);
    /// Locks the encoder's `pause.mutex`.
    fn lock_pause(&mut self);
    /// The encoder's `pause.ts_offset`, under `pause.mutex`.
    fn pause_ts_offset(&mut self) -> u64;
    /// Unlocks the encoder's `pause.mutex`.
    fn unlock_pause(&mut self);
    /// The packet's `type`.
    fn packet_type(&mut self) -> i32;
    /// The packet's `pts`.
    fn packet_pts(&mut self) -> i64;
    /// The encoder's `encoder_packet_times`.
    fn packet_times(&self) -> &[Self::Time];
    /// Copies entry `index` of `encoder_packet_times` out (the timing the
    /// callbacks get) and erases it from the array.
    fn take_packet_time(&mut self, index: usize);
    /// `blog(LOG_DEBUG, "%s: Encoder packet timing for PTS %" PRId64 " not
    /// found", "send_off_encoder_packet", pts)`.
    fn log_no_packet_time(&mut self, pts: i64);
    /// Locks the encoder's `callbacks_mutex`.
    fn lock_callbacks(&mut self);
    /// The encoder's `callbacks.num`.
    fn callback_count(&mut self) -> usize;
    /// `obs_encoder_send_packet()` for callback `index`, with the timing
    /// taken out by [`SendOff::take_packet_time`] when `with_time`, else
    /// NULL.
    fn send(&mut self, index: usize, with_time: bool);
    /// Unlocks the encoder's `callbacks_mutex`.
    fn unlock_callbacks(&mut self);
    /// `encoded_frames++`.
    fn count_encoded_frame(&mut self);
}

/// `send_off_encoder_packet()`.
pub fn send_off<S: SendOff>(_send_off: &mut S, _success: bool, _received: bool) {
    todo!("#6687 GREEN")
}
