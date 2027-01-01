//! The consumer thread of a PipeWire audio capture (`pipewire-audio.c.h`).
//!
//! The RT thread fills one ring per channel and stores the time the last
//! buffer ended. The consumer hands the rings to libobs in chunks, and this
//! module gives it the channels it reads, the speaker layout it reports and
//! each chunk's timestamp. The rings, the semaphore and the thread stay C.

use core::ffi::c_long;

use crate::audio_layout::MAX_CHANNELS;

/// `PW_AUDIO_DEFAULT_QUANTUM`: the quantum of a setting that is not one.
pub const DEFAULT_QUANTUM: u32 = 128;

/// `struct obs_pipewire_audio_clock`: the timestamps a consumer handed out.
/// All zero before the first chunk.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Clock {
    /// The end of the buffer the current batch is anchored to.
    pub anchor_end_ts: u64,
    /// The timestamp of the last chunk.
    pub last_chunk_ts: u64,
    /// Where the last chunk ended.
    pub next_expected_ts: u64,
    /// A chunk was handed out.
    pub has_emitted: bool,
    /// The current batch has the anchor of the one before: no buffer came in
    /// between, so its chunks follow the last one.
    pub stale_anchor: bool,
}

/// `util_mul_div64` of libobs on Linux, without 128 bits.
fn mul_div64(num: u64, mul: u64, div: u64) -> u64 {
    todo!("{num} {mul} {div}")
}

/// When the first of `remaining` frames at `rate` started, if the last of
/// them ended at `end_ts`. 0 when that was before 0; `end_ts` without a rate.
pub fn chunk_timestamp_ns(end_ts: u64, remaining: u64, rate: u32) -> u64 {
    todo!("{end_ts} {remaining} {rate}")
}

impl Clock {
    /// Starts a batch of frames whose last one ended at `end_ts`.
    pub fn batch(&mut self, end_ts: u64) {
        todo!("{end_ts}")
    }

    /// The timestamp of the next chunk of `frames`, with `remaining` frames
    /// of the batch left (this chunk's included).
    pub fn chunk(&mut self, remaining: u64, frames: u32, rate: u32) -> u64 {
        todo!("{remaining} {frames} {rate}")
    }
}

/// The channels the consumer reads: the negotiated ones, no more than the
/// capture was configured for (all of libobs' when it was not).
pub fn channels(configured: u32, negotiated: c_long) -> u32 {
    todo!("{configured} {negotiated} {MAX_CHANNELS}")
}

/// The `enum speaker_layout` of `channels`; `SPEAKERS_UNKNOWN` (0) when
/// libobs has none.
pub fn speakers(channels: u32) -> u32 {
    todo!("{channels}")
}

/// The quantum of a capture or output setting: one of PipeWire's from 32 to
/// 1024 frames, or [`DEFAULT_QUANTUM`].
pub fn quantum(raw: i64) -> u32 {
    todo!("{raw}")
}
