//! Lock-free multi-channel SPSC input capture ring and buffer-start timestamp
//! helpers for decoupling `obs_source_output_audio()` off the real-time ASIO
//! `bufferSwitch` / `bufferSwitchTimeInfo` hardware interrupt callback (#8112).

#![deny(unsafe_code)]

/// Metadata for one drained chunk of planar `f32` audio from [`AsioInputRing`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DrainedInputChunk {
    pub frames: u32,
    pub sample_rate: u32,
    pub active_mask: u64,
    pub timestamp_ns: u64,
}

/// Converts `frames` at `sample_rate` Hz to nanoseconds using overflow-free
/// 128-bit integer arithmetic (matching `util_mul_div64(frames, 1e9, sample_rate)`).
#[must_use]
pub const fn frames_to_ns(_frames: u64, _sample_rate: u32) -> u64 {
    0
}

/// Computes the buffer-start timestamp by subtracting the captured block
/// duration (`frames / sample_rate`) from the callback arrival / PLL timestamp
/// with saturating subtraction at `0`.
#[must_use]
pub const fn buffer_start_timestamp_ns(
    callback_end_ts_ns: u64,
    _frames: u32,
    _sample_rate: u32,
) -> u64 {
    // RED stub: does not subtract buffer duration yet (matches old bug on master).
    callback_end_ts_ns
}

/// Lock-free multi-channel SPSC input capture ring bridging the real-time ASIO
/// callback (single producer) and a non-RT OBS input consumer thread (single consumer).
pub struct AsioInputRing {
    _private: (),
}

impl AsioInputRing {
    /// Creates an input capture ring for `input_channels` hardware inputs
    /// (clamped to [`crate::MAX_DEVICE_CHANNELS`]) with at least `min_capacity_frames`
    /// frames of headroom per channel.
    #[must_use]
    pub fn new(_input_channels: usize, _min_capacity_frames: usize) -> Option<Self> {
        todo!("AsioInputRing::new (#8112)")
    }

    /// Number of hardware input channels managed by this ring.
    #[must_use]
    pub fn input_channels(&self) -> usize {
        todo!("AsioInputRing::input_channels (#8112)")
    }

    /// Usable per-channel frame capacity.
    #[must_use]
    pub fn capacity_frames(&self) -> usize {
        todo!("AsioInputRing::capacity_frames (#8112)")
    }

    /// Producer-side (RT callback) non-blocking push of one planar `f32` block.
    ///
    /// Returns `true` if the block was enqueued, or `false` on overrun (in which
    /// case no partial channel writes occur and overrun counters are incremented).
    pub fn push_planar(
        &self,
        _planes: &[&[f32]],
        _frames: usize,
        _active_mask: u64,
        _timestamp_ns: u64,
        _sample_rate: u32,
    ) -> bool {
        todo!("AsioInputRing::push_planar (#8112)")
    }

    /// Consumer-side (non-RT thread) bounded drain of up to `max_frames` frames
    /// into `out_planes`, returning chunk metadata with monotonically advancing
    /// timestamps. Returns `None` when no data is available.
    pub fn drain_chunk(
        &self,
        _out_planes: &mut [&mut [f32]],
        _max_frames: usize,
    ) -> Option<DrainedInputChunk> {
        todo!("AsioInputRing::drain_chunk (#8112)")
    }

    /// Atomically reads and resets `(overrun_events, overrun_frames)` for
    /// deferred logging off the real-time thread.
    pub fn take_overruns(&self) -> (u64, u64) {
        todo!("AsioInputRing::take_overruns (#8112)")
    }

    /// Consumer-side clear of all queued frames, metadata, and timestamp state.
    pub fn clear(&self) {
        todo!("AsioInputRing::clear (#8112)")
    }
}
