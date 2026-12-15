//! `send_off_encoder_packet()` (`libobs/obs-encoder-send-packets.c.h`,
//! #6687): the hand-off of one encoded packet. `do_encode()`
//! ([`crate::encoder_do_encode`]) and the GPU encode thread (still C) call it
//! after each encode.
//!
//! A failed encode logs `Error encoding with encoder '<name>'` and runs
//! `full_stop()`, and nothing else. A packet that was not received is
//! ignored. Otherwise the first received packet's DTS (in microseconds)
//! becomes the encoder's `offset_usec`, once; the packet's `dts_usec` is the
//! system time ([`ts::system`]) and its `sys_dts_usec` that plus the pause
//! offset, read under `pause.mutex` ([`ts::paused`]). A video packet then
//! takes the newest timing entry with its PTS out of the encoder's
//! `encoder_packet_times` ([`ts::find`]), or logs at debug level that there
//! is none. Under `callbacks_mutex` every callback, newest first, gets the
//! packet and that timing (NULL when none was found) through
//! `obs_encoder_send_packet()`. Last, a video packet counts one encoded
//! frame.
//!
//! Every read, write and call goes through [`SendOff`], so the encoder, its
//! locks, its timing array, its callbacks, the packet and the log stay in C.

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

use crate::encoder_packet_ts as ts;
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
    /// Enters the shared refcounted packet fan-out scope under
    /// `callbacks_mutex` for `callback_count` callbacks.
    fn begin_fanout(&mut self, _callback_count: usize) {}
    /// Leaves the fan-out scope before unlocking `callbacks_mutex`.
    fn end_fanout(&mut self) {}
    /// Releases any shared fan-out reference after unlocking
    /// `callbacks_mutex`.
    fn release_fanout(&mut self) {}
    /// `encoded_frames++`.
    fn count_encoded_frame(&mut self);
}

/// `send_off_encoder_packet()`.
pub fn send_off<S: SendOff>(send_off: &mut S, success: bool, received: bool) {
    if !success {
        send_off.log_encode_error();
        send_off.full_stop();
        return;
    }
    if !received {
        return;
    }

    if !send_off.first_received() {
        let offset = ts::dts_usec(send_off.packet_dts(), send_off.packet_timebase_den());
        send_off.set_offset_usec(offset);
        send_off.set_first_received();
    }

    // System time keeps the packet in sync with other encoders.
    let start_ts = send_off.start_ts();
    let dts_usec = ts::dts_usec(send_off.packet_dts(), send_off.packet_timebase_den());
    let dts_usec = ts::system(start_ts, dts_usec, send_off.offset_usec());
    send_off.set_dts_usec(dts_usec);
    send_off.set_sys_dts_usec(dts_usec);

    send_off.lock_pause();
    let sys_dts_usec = ts::paused(dts_usec, send_off.pause_ts_offset());
    send_off.set_sys_dts_usec(sys_dts_usec);
    send_off.unlock_pause();

    // The timing entry with this PTS leaves the array, so it never fills.
    let mut found = false;
    if send_off.packet_type() == VIDEO {
        let pts = send_off.packet_pts();
        if let Some(index) = ts::find(send_off.packet_times(), pts) {
            send_off.take_packet_time(index);
            found = true;
        } else {
            send_off.log_no_packet_time(pts);
        }
    }

    send_off.lock_callbacks();
    let count = send_off.callback_count();
    send_off.begin_fanout(count);
    let mut index = count;
    while let Some(previous) = index.checked_sub(1) {
        send_off.send(previous, found);
        index = previous;
    }
    send_off.end_fanout();
    send_off.unlock_callbacks();
    send_off.release_fanout();

    if send_off.packet_type() == VIDEO {
        send_off.count_encoded_frame();
    }
}
