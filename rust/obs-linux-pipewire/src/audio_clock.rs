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
    let rem = num % div;
    (num / div)
        .wrapping_mul(mul)
        .wrapping_add(rem.wrapping_mul(mul) / div)
}

const NS: u64 = 1_000_000_000;

/// When the first of `remaining` frames at `rate` started, if the last of
/// them ended at `end_ts`. 0 when that was before 0; `end_ts` without a rate.
pub fn chunk_timestamp_ns(end_ts: u64, remaining: u64, rate: u32) -> u64 {
    if rate == 0 {
        return end_ts;
    }
    end_ts.saturating_sub(mul_div64(remaining, NS, u64::from(rate)))
}

impl Clock {
    /// Starts a batch of frames whose last one ended at `end_ts`.
    pub fn batch(&mut self, end_ts: u64) {
        self.stale_anchor = self.has_emitted && end_ts == self.anchor_end_ts;
        self.anchor_end_ts = end_ts;
    }

    /// The timestamp of the next chunk of `frames`, with `remaining` frames
    /// of the batch left (this chunk's included).
    ///
    /// Without a rate the chunk takes no time: the C never hands one out.
    pub fn chunk(&mut self, remaining: u64, frames: u32, rate: u32) -> u64 {
        let mut ts = if self.stale_anchor {
            self.next_expected_ts
        } else {
            chunk_timestamp_ns(self.anchor_end_ts, remaining, rate)
        };
        if self.has_emitted && ts <= self.last_chunk_ts {
            ts = self.next_expected_ts;
        }
        let length = if rate == 0 {
            0
        } else {
            mul_div64(u64::from(frames), NS, u64::from(rate))
        };
        self.last_chunk_ts = ts;
        self.next_expected_ts = ts.wrapping_add(length);
        self.has_emitted = true;
        ts
    }
}

/// The channels the consumer reads: the negotiated ones, no more than the
/// capture was configured for (all of libobs' when it was not).
pub fn channels(configured: u32, negotiated: c_long) -> u32 {
    const MAX: u32 = MAX_CHANNELS as u32;
    let most = if (1..=MAX).contains(&configured) {
        configured
    } else {
        MAX
    };
    // The C reads the `long` as `uint32_t`: a negative count is large.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let negotiated = negotiated as u32;
    negotiated.min(most)
}

/// The `enum speaker_layout` of `channels`; `SPEAKERS_UNKNOWN` (0) when
/// libobs has none.
pub fn speakers(channels: u32) -> u32 {
    match channels {
        1..=6 | 8 => channels,
        _ => 0,
    }
}

/// The quantum of a capture or output setting: one of PipeWire's from 32 to
/// 1024 frames, or [`DEFAULT_QUANTUM`].
pub fn quantum(raw: i64) -> u32 {
    match raw {
        32 | 64 | 128 | 256 | 512 | 1024 => u32::try_from(raw).unwrap_or(DEFAULT_QUANTUM),
        _ => DEFAULT_QUANTUM,
    }
}
