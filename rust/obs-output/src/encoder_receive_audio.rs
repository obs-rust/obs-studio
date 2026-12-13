//! `receive_audio()` (`libobs/obs-encoder-receive-audio.c.h`, #6696): the
//! raw-audio callback of an audio encoder, which `add_connection()` connects
//! to its audio output, run once per audio packet on the audio thread, with
//! the static helpers only it uses (`clear_audio()`, `push_back_audio()`,
//! `calc_offset_size()`, `start_from_buffer()`, `buffer_audio()` and
//! `send_audio_data()`).
//!
//! Inside the `receive_audio` profiler scope, on the call's own copy of the
//! packet:
//! - on the first packet (`first_received` not set) the packet's timestamp
//!   becomes `first_raw_ts`, `first_received` is set and the input deques
//!   are freed;
//! - `audio_pause_check()` can drop the packet (and can cut its front);
//! - `buffer_audio()`, inside its own profiler scope, takes a strong
//!   reference to paired encoder 0 (an audio encoder has at most one) and,
//!   while the audio has no start time, waits for the video's start
//!   ([`audio_start::no_video`], [`audio_start::packet_start`]), or starts at
//!   it: the packet truncated, the deques cleared, or the buffered audio
//!   replayed from the video's start (`start_from_buffer()`); without a
//!   paired encoder the audio starts at the packet. Then the packet's planes
//!   go into the deques and the reference is released (`NULL` when none);
//! - while plane 0 holds a whole frame ([`audio_start::can_send`]),
//!   `send_audio_data()` pops one frame of each plane into the output
//!   buffers, hands it to `do_encode()` with no timestamp, and a successful
//!   encode steps `cur_pts` ([`audio_start::audio_pts`]); a failed one ends
//!   the loop.
//!
//! Every read, write and call goes through [`ReceiveAudio`], so the encoder,
//! its deques and output buffers, the paired reference, the pause check,
//! the encode and the profiler stay in C.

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

/// `MAX_AV_PLANES`: `start_from_buffer()` takes and frees every plane, not
/// only the encoder's.
pub const MAX_AV_PLANES: usize = 8;

/// Paired encoder 0, as `buffer_audio()` reads it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Paired {
    /// No paired encoder, or its weak reference gave none: nothing held
    /// (the release gets `NULL`).
    None,
    /// A strong reference, held until [`ReceiveAudio::paired_release`].
    Alive,
}

/// Which audio `push_back_audio()` pushes into the deques.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    /// The call's copy of the packet.
    Packet,
    /// The buffered audio `start_from_buffer()` took out of the deques.
    Buffer,
}

/// One audio packet of an audio encoder, as [`receive_audio`] sees it.
pub trait ReceiveAudio {
    /// `profile_start(receive_audio_name)`.
    fn profile_start(&mut self);
    /// Copies the packet into the call's own `struct audio_data`.
    fn copy_packet(&mut self);
    /// The copy's `timestamp`.
    fn timestamp(&mut self) -> u64;
    /// The copy's `frames`.
    fn frames(&mut self) -> u32;
    /// `os_atomic_load_bool(&encoder->first_received)`.
    fn first_received(&mut self) -> bool;
    /// Sets the encoder's `first_raw_ts`.
    fn set_first_raw_ts(&mut self, timestamp: u64);
    /// `os_atomic_set_bool(&encoder->first_received, true)`.
    fn mark_first_received(&mut self);
    /// The encoder's `planes`.
    fn planes(&mut self) -> usize;
    /// `deque_free()` of input deque `plane`.
    fn input_free(&mut self, plane: usize);
    /// The encoder's `samplerate`.
    fn samplerate(&mut self) -> u32;
    /// `audio_pause_check(&encoder->pause, &copy, samplerate,
    /// sizeof(float))`: true drops the packet.
    fn pause_check(&mut self, samplerate: u32) -> bool;
    /// `profile_start(buffer_audio_name)`.
    fn buffer_profile_start(&mut self);
    /// The encoder's `blocksize`.
    fn blocksize(&mut self) -> usize;
    /// The encoder's `paired_encoders.num`.
    fn paired_count(&mut self) -> usize;
    /// `obs_weak_encoder_get_encoder()` of paired encoder 0.
    fn paired_get(&mut self) -> Paired;
    /// `os_atomic_load_bool(&paired->start_ts_set)` of the one held.
    fn paired_start_ts_set(&mut self) -> bool;
    /// The held paired encoder's `start_ts`.
    fn paired_start_ts(&mut self) -> u64;
    /// `obs_encoder_release()` of the one held, `NULL` when none.
    fn paired_release(&mut self);
    /// The encoder's `start_ts`.
    fn start_ts(&mut self) -> u64;
    /// Sets the encoder's `start_ts`.
    fn set_start_ts(&mut self, start_ts: u64);
    /// The encoder's `first_raw_ts`.
    fn first_raw_ts(&mut self) -> u64;
    /// The `size` of input deque 0.
    fn input_size(&mut self) -> usize;
    /// Takes input deque `plane`'s data into the buffered audio's plane and
    /// zeroes the deque (`start_from_buffer()`).
    fn take_input(&mut self, plane: usize);
    /// `deque_push_back()` of `size` bytes of `source`'s plane from
    /// `offset` into input deque `plane`.
    fn push_back(&mut self, source: Source, plane: usize, offset: usize, size: usize);
    /// `bfree()` of the buffered audio's plane.
    fn free_taken(&mut self, plane: usize);
    /// `profile_end(buffer_audio_name)`.
    fn buffer_profile_end(&mut self);
    /// The encoder's `framesize_bytes`.
    fn framesize_bytes(&mut self) -> usize;
    /// Zeroes the encode frame.
    fn frame_zero(&mut self);
    /// `deque_pop_front()` of `framesize_bytes` from input deque `plane`
    /// into output buffer `plane`.
    fn pop_front(&mut self, plane: usize);
    /// Sets the encode frame's plane to output buffer `plane`, its line
    /// size to `framesize_bytes`.
    fn frame_plane(&mut self, plane: usize);
    /// The encoder's `framesize`.
    fn framesize(&mut self) -> usize;
    /// The encoder's `cur_pts`.
    fn cur_pts(&mut self) -> i64;
    /// Sets the encode frame's `frames` and `pts`.
    fn frame_set(&mut self, frames: u32, pts: i64);
    /// `do_encode()` of the encode frame with no timestamp.
    fn encode(&mut self) -> bool;
    /// Sets the encoder's `cur_pts`.
    fn set_cur_pts(&mut self, pts: i64);
    /// `profile_end(receive_audio_name)`.
    fn profile_end(&mut self);
}

/// `receive_audio()`.
#[allow(clippy::todo, clippy::needless_pass_by_ref_mut)]
pub fn receive_audio<R: ReceiveAudio>(_audio: &mut R) {
    todo!("#6696 GREEN")
}
