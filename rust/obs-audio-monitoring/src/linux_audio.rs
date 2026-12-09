//! Linux low-latency audio helpers: ALSA `mmap` access selection and fused `S24_3LE`
//! widening, PipeWire `SPA_DATA_MemFd` / `PW_KEY_NODE_LATENCY` quantum negotiation,
//! and JACK2 RT-safe SPSC ring handoff (#6353).

use core::sync::atomic::AtomicU64;

use crate::contiguous_ring::ContiguousSpscFifo;

/// Valid PipeWire audio quantum sizes in frames.
pub const VALID_PIPEWIRE_QUANTA: &[u32] = &[32, 64, 128, 256, 512, 1024];

/// ALSA PCM access mode priority order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AlsaAccessMode {
    /// Zero-copy kernel/user interleaved `mmap` ring buffer.
    MmapInterleaved,
    /// Zero-copy kernel/user planar `mmap` ring buffer.
    MmapNonInterleaved,
    /// Standard `snd_pcm_readi` fallback.
    RwInterleaved,
}

/// Select the best ALSA PCM access mode supported by the device.
pub fn select_alsa_access(
    _supports_mmap_interleaved: bool,
    _supports_mmap_noninterleaved: bool,
    _supports_rw_interleaved: bool,
) -> Option<AlsaAccessMode> {
    None
}

/// Widen packed 24-bit little-endian signed samples (`S24_3LE`) directly into `i32`
/// (left-justified in the upper 24 bits, matching OBS's `AUDIO_FORMAT_32BIT`).
/// Returns the number of widened samples written to `dst`.
pub fn widen_s24_3le_to_s32(_src: &[u8], _dst: &mut [i32]) -> usize {
    0
}

/// Format `PW_KEY_NODE_LATENCY` (`"<quantum>/<sample_rate>"`) for a PipeWire stream.
pub fn format_node_latency(_quantum_frames: u32, _sample_rate: u32) -> Option<String> {
    None
}

/// Check whether a PipeWire audio buffer qualifies for zero-copy planar `f32` pass-through.
pub fn is_zero_copy_planar_f32(
    _spa_format_f32p: bool,
    _data_is_memfd: bool,
    _planes: usize,
    _channels: usize,
) -> bool {
    false
}

/// Lock-free planar SPSC ring bridge decoupling a real-time JACK process callback
/// from non-RT OBS audio delivery or output consumption.
pub struct JackRtBridge {
    _rings: Vec<ContiguousSpscFifo>,
    _last_timestamp_ns: AtomicU64,
    _dropped_frames: AtomicU64,
    _underrun_frames: AtomicU64,
}

impl JackRtBridge {
    pub fn new(_channels: usize, _capacity_frames: usize) -> Option<Self> {
        None
    }

    pub fn channels(&self) -> usize {
        0
    }

    pub fn push_planar(&self, _planes: &[&[f32]], _timestamp_ns: u64) -> usize {
        0
    }

    pub fn pop_planar(&self, _out_planes: &mut [&mut [f32]]) -> (usize, u64) {
        (0, 0)
    }

    pub fn pull_output_planar(&self, _out_planes: &mut [&mut [f32]]) -> usize {
        0
    }

    pub fn dropped_frames(&self) -> u64 {
        0
    }

    pub fn underrun_frames(&self) -> u64 {
        0
    }
}
