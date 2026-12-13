//! `do_encode()` (`libobs/obs-encoder-do-encode.c.h`, #6690): one encode
//! of one frame. `receive_video()` (with the frame's timestamp) and
//! `send_audio_data()` (without one) call it for every frame a non-texture
//! encoder takes.
//!
//! Inside the `do_encode` profiler scope: the encoder's `encode(<name>)`
//! profiler name is stored once, on the first encode. A requested
//! reconfigure is cleared and runs `info.update()`, timed for the source
//! profiler. The packet starts zeroed, with the timebase
//! ([`ts::timebase`]: `timebase_num * frame_rate_divisor` and
//! `timebase_den`) and the encoder set. The frame encode request time is
//! read just before `info.encode()`, which runs in its own profiler scope
//! and timed for the source profiler. With a frame timestamp, a timing
//! entry is appended to `encoder_packet_times` before the hand-off: its
//! request complete time (read after the append) when the encode succeeded,
//! else 0, the frame's PTS, the timestamp and the request time. Then
//! `send_off_encoder_packet()` gets the result, and `do_encode()` returns
//! whether the encode succeeded.
//!
//! Every read, write and call goes through [`DoEncode`], so the encoder,
//! the plugin, the profiler, the clock, the timing array and the hand-off
//! stay in C.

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

/// What `info.encode()` returned.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Encoded {
    /// Its return value.
    pub success: bool,
    /// The `received` it wrote (false when it wrote none).
    pub received: bool,
}

/// One frame's encode, as [`do_encode`] sees it.
pub trait DoEncode {
    /// `profile_start(do_encode_name)`.
    fn profile_start(&mut self);
    /// Whether the encoder's `profile_encoder_encode_name` is set.
    fn encode_profile_name_set(&mut self) -> bool;
    /// Stores `encode(<name>)` in the profiler name store as the encoder's
    /// `profile_encoder_encode_name`.
    fn store_encode_profile_name(&mut self);
    /// The encoder's `reconfigure_requested`.
    fn reconfigure_requested(&mut self) -> bool;
    /// Clears the encoder's `reconfigure_requested`.
    fn clear_reconfigure_requested(&mut self);
    /// `info.update()` with the encoder's settings, timed for the source
    /// profiler as a settings update.
    fn update(&mut self);
    /// The encoder's `timebase_num`.
    fn timebase_num(&mut self) -> u32;
    /// The encoder's `timebase_den`.
    fn timebase_den(&mut self) -> u32;
    /// The encoder's `frame_rate_divisor`.
    fn frame_rate_divisor(&mut self) -> u32;
    /// Sets the packet's `timebase_num` and `timebase_den`.
    fn set_packet_timebase(&mut self, num: i32, den: i32);
    /// Sets the packet's `encoder`.
    fn set_packet_encoder(&mut self);
    /// `os_gettime_ns()`.
    fn now(&mut self) -> u64;
    /// `info.encode()` of the frame into the packet, inside the encoder's
    /// `encode(<name>)` profiler scope and timed for the source profiler.
    fn encode(&mut self) -> Encoded;
    /// Whether the caller gave a frame timestamp.
    fn has_frame_cts(&mut self) -> bool;
    /// Appends a zeroed entry to the encoder's `encoder_packet_times`.
    fn push_time(&mut self);
    /// Writes the appended entry: `ferc`, then the frame's PTS, the frame
    /// timestamp and `fer`.
    fn fill_time(&mut self, ferc: u64, fer: u64);
    /// `send_off_encoder_packet()` with the packet.
    fn send_off(&mut self, encoded: Encoded);
    /// `profile_end(do_encode_name)`.
    fn profile_end(&mut self);
}

/// `do_encode()`: true when the encode succeeded.
pub fn do_encode<E: DoEncode>(encode: &mut E) -> bool {
    encode.profile_start();
    if !encode.encode_profile_name_set() {
        encode.store_encode_profile_name();
    }

    if encode.reconfigure_requested() {
        encode.clear_reconfigure_requested();
        encode.update();
    }

    let timebase = ts::timebase(
        encode.timebase_num(),
        encode.timebase_den(),
        encode.frame_rate_divisor(),
    );
    encode.set_packet_timebase(timebase.num, timebase.den);
    encode.set_packet_encoder();

    // The frame encode request time, just before the request.
    let fer = encode.now();
    let encoded = encode.encode();

    // The frame timing entry the packet's PTS finds in the hand-off.
    if encode.has_frame_cts() {
        encode.push_time();
        let ferc = if encoded.success { encode.now() } else { 0 };
        encode.fill_time(ferc, fer);
    }
    encode.send_off(encoded);

    encode.profile_end();
    encoded.success
}
