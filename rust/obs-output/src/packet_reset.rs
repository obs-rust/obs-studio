//! `reset_packet_data()`, `preserve_active()` and `begin_delayed_capture()`
//! (`libobs/obs-output-packet-reset.c.h`): the packet bookkeeping reset every
//! encoded start takes, the preserve-on-disconnect decision and the start of a
//! capture behind an active delay.
//!
//! [`reset_packet_data`] empties what the interleaver fills: the audio state
//! (`received_audio`, `highest_audio_ts`), each video track's packet-time ring
//! (`encoder_packet_times[i].num = 0`, which drops the entries and keeps the
//! storage, so the next packet reuses the first slot), each video track's
//! `received_video`, `video_offsets` and `highest_video_ts` (`INT64_MIN`, the
//! value the offset logic compares against), each audio track's `audio_offsets`,
//! and finally the interleaved queue itself, which is released and not kept.
//! `delay_flags` is not touched: a reset does not change whether a reconnect
//! preserves the queue.
//!
//! [`preserve_active`] is one test of [`OBS_OUTPUT_DELAY_PRESERVE`] in
//! `delay_flags`.
//!
//! [`begin_delayed_capture`] refuses when the output is already capturing,
//! touching nothing. Otherwise it takes `interleaved_mutex`, resets the packet
//! data, marks the output capturing and unlocks, then signals either
//! "reconnect_success" (and clears `reconnecting`) or "start", and answers
//! true. The reset is inside the lock; both signals are outside it.
//!
//! [`Output`] is the seam: every method is one step of the original, in the
//! order the original took it, and every field it touches stays C.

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

use crate::delay::OBS_OUTPUT_DELAY_PRESERVE;
use crate::interleave::{MAX_OUTPUT_AUDIO_ENCODERS, MAX_OUTPUT_VIDEO_ENCODERS};

/// The output, as the three functions see it.
pub trait Output {
    /// `output->received_audio = false`.
    fn clear_received_audio(&mut self);

    /// `output->highest_audio_ts = 0`.
    fn clear_highest_audio_ts(&mut self);

    /// `output->encoder_packet_times[slot].num = 0`: the ring's entries are
    /// dropped, its storage kept.
    fn clear_packet_times(&mut self, slot: usize);

    /// `output->received_video[slot] = false`.
    fn clear_received_video(&mut self, slot: usize);

    /// `output->video_offsets[slot] = 0`.
    fn clear_video_offset(&mut self, slot: usize);

    /// `output->highest_video_ts[slot] = INT64_MIN`.
    fn set_lowest_video_ts(&mut self, slot: usize);

    /// `output->audio_offsets[slot] = 0`.
    fn clear_audio_offset(&mut self, slot: usize);

    /// `free_packets(output)`: every queued packet is released and the queue
    /// is freed.
    fn free_packets(&mut self);

    /// `output->delay_flags`.
    fn delay_flags(&mut self) -> u32;

    /// `delay_capturing(output)`.
    fn delay_capturing(&mut self) -> bool;

    /// `pthread_mutex_lock(&output->interleaved_mutex)`.
    fn lock_interleaved(&mut self);

    /// `pthread_mutex_unlock(&output->interleaved_mutex)`.
    fn unlock_interleaved(&mut self);

    /// `os_atomic_set_bool(&output->delay_capturing, true)`.
    fn set_delay_capturing(&mut self);

    /// `reconnecting(output)`.
    fn reconnecting(&mut self) -> bool;

    /// `signal_reconnect_success(output)`.
    fn signal_reconnect_success(&mut self);

    /// `os_atomic_set_bool(&output->reconnecting, false)`.
    fn clear_reconnecting(&mut self);

    /// `signal_start(output)`.
    fn signal_start(&mut self);
}

/// `reset_packet_data()`: empty the packet bookkeeping of one start.
pub fn reset_packet_data<O: Output>(output: &mut O) {
    output.clear_received_audio();
    output.clear_highest_audio_ts();

    for slot in 0..MAX_OUTPUT_VIDEO_ENCODERS {
        output.clear_packet_times(slot);
    }

    for slot in 0..MAX_OUTPUT_VIDEO_ENCODERS {
        output.clear_received_video(slot);
        output.clear_video_offset(slot);
        output.set_lowest_video_ts(slot);
    }
    for slot in 0..MAX_OUTPUT_AUDIO_ENCODERS {
        output.clear_audio_offset(slot);
    }

    output.free_packets();
}

/// `preserve_active()`: does a reconnect hold the delayed queue?
#[must_use]
pub fn preserve_active<O: Output>(output: &mut O) -> bool {
    output.delay_flags() & OBS_OUTPUT_DELAY_PRESERVE != 0
}

/// `begin_delayed_capture()`: begin capturing behind an active delay.
#[must_use]
pub fn begin_delayed_capture<O: Output>(output: &mut O) -> bool {
    if output.delay_capturing() {
        return false;
    }

    output.lock_interleaved();
    reset_packet_data(output);
    output.set_delay_capturing();
    output.unlock_interleaved();

    if output.reconnecting() {
        output.signal_reconnect_success();
        output.clear_reconnecting();
    } else {
        output.signal_start();
    }

    true
}
