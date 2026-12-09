//! macOS CoreAudio HAL low-latency buffer negotiation, Aggregate Device multi-channel
//! routing, and lock-free HAL monitoring ring buffer (#6353).

use core::sync::atomic::AtomicU64;

use crate::contiguous_ring::ContiguousSpscFifo;

/// User-selectable CoreAudio HAL buffer frame sizes.
pub const VALID_COREAUDIO_BUFFER_FRAMES: &[u32] = &[32, 64, 128, 256];

/// Negotiate `kAudioDevicePropertyBufferFrameSize` clamped to the device's supported range.
/// Returns `None` when `requested == 0` (keep device default) or when the range is invalid.
pub fn negotiate_hal_buffer_frames(
    _requested: u32,
    _min_frames: u32,
    _max_frames: u32,
) -> Option<u32> {
    None
}

/// Build an Aggregate Device channel map for `obs_channels` starting at `channel_offset`
/// within a device exposing `device_channels` total inputs. Out-of-range slots map to `-1`.
pub fn build_aggregate_channel_map(
    _obs_channels: usize,
    _device_channels: usize,
    _channel_offset: usize,
) -> Vec<i32> {
    Vec::new()
}

/// Lock-free multi-channel ring buffer feeding a CoreAudio HAL `AudioDeviceIOProc`
/// without locks, allocations, or `deque` copies on the RT thread.
pub struct CoreAudioHalRing {
    _rings: Vec<ContiguousSpscFifo>,
    _underrun_frames: AtomicU64,
    _overrun_frames: AtomicU64,
}

impl CoreAudioHalRing {
    pub fn new(_channels: usize, _capacity_frames: usize) -> Option<Self> {
        None
    }

    pub fn channels(&self) -> usize {
        0
    }

    pub fn push_planar(&self, _planes: &[&[f32]]) -> usize {
        0
    }

    pub fn pull_interleaved(&self, _out_interleaved: &mut [f32]) -> usize {
        0
    }

    pub fn pull_planar(&self, _out_planes: &mut [&mut [f32]]) -> usize {
        0
    }

    pub fn underrun_frames(&self) -> u64 {
        0
    }

    pub fn overrun_frames(&self) -> u64 {
        0
    }
}
