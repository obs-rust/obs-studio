//! High-performance ASIO audio DSP, ring-buffer bank, routing, and real-time host core.
//!
//! Improvements over upstream `plugins/win-asio/`:
//! - Monomorphized SIMD (`AVX2`/`SSE2` on x86_64, portable auto-vectorized elsewhere)
//!   sample format conversion for all 6 Steinberg ASIO sample types.
//! - Cache-line-padded power-of-two lock-free SPSC ring buffers (`AsioOutputBank`).
//! - Single-pass ring-to-driver output conversion (no redundant intermediate copy).
//! - Active-input-channel bitmask so unused channels on 32-64ch interfaces are skipped.
//! - Atomic cached OBS audio info & deferred RT diagnostic flags (zero global queries,
//!   zero heap allocations, zero locks, and zero logging inside `bufferSwitch`).

#![deny(unsafe_code)]

pub mod clock_pll;
pub mod platform;

#[allow(unsafe_code)]
pub mod ffi;

use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

use obs_audio_monitoring::contiguous_ring::{ContiguousSpscFifo, RingBacking};
use obs_audio_monitoring::spsc_fifo::SpscFifo;

/// Maximum number of OBS audio mixes (`MAX_AUDIO_MIXES`).
pub const MAX_AUDIO_MIXES: usize = 6;

/// Mix index reserved for the low-latency monitoring mix track.
pub const MONITORING_MIX_INDEX: usize = MAX_AUDIO_MIXES;

/// Maximum audio channels per OBS source/output (`MAX_AUDIO_CHANNELS`).
pub const MAX_OBS_AUDIO_CHANNELS: usize = 8;

/// Maximum ASIO device channels supported per direction (`MAX_DEVICE_CHANNELS`).
pub const MAX_DEVICE_CHANNELS: usize = 32;

/// Number of ASIO output FIFO blocks buffered per output channel.
pub const ASIO_OUTPUT_FIFO_BLOCKS: usize = 8;

/// Supported Steinberg ASIO sample formats (`ASIOSampleType`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum AsioSampleFormat {
    Int16Lsb = 16,
    Int24Lsb = 17,
    Int32Lsb = 18,
    Float32Lsb = 19,
    Int32Lsb16 = 24,
    Int32Lsb24 = 27,
}

impl AsioSampleFormat {
    /// Parses a Steinberg `ASIOSampleType` discriminant.
    #[must_use]
    pub const fn from_asio_type(asio_type: i32) -> Option<Self> {
        match asio_type {
            16 => Some(Self::Int16Lsb),
            17 => Some(Self::Int24Lsb),
            18 => Some(Self::Int32Lsb),
            19 => Some(Self::Float32Lsb),
            24 => Some(Self::Int32Lsb16),
            27 => Some(Self::Int32Lsb24),
            _ => None,
        }
    }

    /// Bytes per sample in the ASIO hardware buffer.
    #[must_use]
    pub const fn byte_stride(self) -> usize {
        match self {
            Self::Int16Lsb => 2,
            Self::Int24Lsb => 3,
            Self::Int32Lsb | Self::Float32Lsb | Self::Int32Lsb16 | Self::Int32Lsb24 => 4,
        }
    }

    /// Significant bit depth of the format.
    #[must_use]
    pub const fn bit_depth(self) -> u32 {
        match self {
            Self::Int16Lsb | Self::Int32Lsb16 => 16,
            Self::Int24Lsb | Self::Int32Lsb24 => 24,
            Self::Int32Lsb | Self::Float32Lsb => 32,
        }
    }

    /// True if the hardware buffer holds IEEE 754 `f32` directly.
    #[must_use]
    pub const fn is_float(self) -> bool {
        matches!(self, Self::Float32Lsb)
    }
}

/// Converts samples from an ASIO hardware buffer into planar `f32`.
pub fn convert_to_float(format: AsioSampleFormat, src: &[u8], dst: &mut [f32]) {
    match format {
        AsioSampleFormat::Int16Lsb => platform::int16_lsb_to_f32(src, dst),
        AsioSampleFormat::Int24Lsb => platform::int24_lsb_to_f32(src, dst),
        AsioSampleFormat::Int32Lsb => platform::int32_lsb_to_f32(src, dst),
        AsioSampleFormat::Float32Lsb => platform::float32_lsb_to_f32(src, dst),
        AsioSampleFormat::Int32Lsb16 => platform::int32_lsb16_to_f32(src, dst),
        AsioSampleFormat::Int32Lsb24 => platform::int32_lsb24_to_f32(src, dst),
    }
}

/// Converts planar `f32` samples into an ASIO hardware buffer with saturation clamping.
pub fn convert_from_float(format: AsioSampleFormat, src: &[f32], dst: &mut [u8]) {
    match format {
        AsioSampleFormat::Int16Lsb => platform::f32_to_int16_lsb(src, dst),
        AsioSampleFormat::Int24Lsb => platform::f32_to_int24_lsb(src, dst),
        AsioSampleFormat::Int32Lsb => platform::f32_to_int32_lsb(src, dst),
        AsioSampleFormat::Float32Lsb => platform::f32_to_float32_lsb(src, dst),
        AsioSampleFormat::Int32Lsb16 => platform::f32_to_int32_lsb16(src, dst),
        AsioSampleFormat::Int32Lsb24 => platform::f32_to_int32_lsb24(src, dst),
    }
}

/// Zeroes `frames` samples in an ASIO hardware buffer.
pub fn clear_hardware_buffer(format: AsioSampleFormat, dst: &mut [u8], frames: usize) {
    let bytes = frames.saturating_mul(format.byte_stride()).min(dst.len());
    dst[..bytes].fill(0);
}

/// Fused interleaved-to-planar conversion for multi-channel hardware buffers
/// (ASIO, WASAPI, ALSA `mmap` including `S24_3LE`, CoreAudio, PipeWire).
pub fn deinterleave_to_planar_f32(
    format: AsioSampleFormat,
    src: &[u8],
    dst_planes: &mut [&mut [f32]],
) {
    let channels = dst_planes.len();
    if channels == 0 {
        return;
    }
    let stride = format.byte_stride();
    let frame_bytes = channels.saturating_mul(stride);
    if frame_bytes == 0 {
        return;
    }
    let frames = dst_planes
        .iter()
        .map(|p| p.len())
        .min()
        .unwrap_or(0)
        .min(src.len() / frame_bytes);
    if frames == 0 {
        return;
    }

    const G16: f32 = 1.0 / 32_768.0;
    const G24: f32 = 1.0 / 8_388_607.0;
    const G32: f64 = 1.0 / 2_147_483_647.0;

    for frame in 0..frames {
        let frame_base = frame * frame_bytes;
        for (ch, plane) in dst_planes.iter_mut().enumerate() {
            let off = frame_base + ch * stride;
            let sample = match format {
                AsioSampleFormat::Int16Lsb => {
                    let v = i16::from_le_bytes([src[off], src[off + 1]]);
                    f32::from(v) * G16
                }
                AsioSampleFormat::Int24Lsb => {
                    let v = i32::from_le_bytes([0, src[off], src[off + 1], src[off + 2]]) >> 8;
                    (v as f32) * G24
                }
                AsioSampleFormat::Int32Lsb => {
                    let v = i32::from_le_bytes([
                        src[off],
                        src[off + 1],
                        src[off + 2],
                        src[off + 3],
                    ]);
                    (f64::from(v) * G32) as f32
                }
                AsioSampleFormat::Float32Lsb => f32::from_le_bytes([
                    src[off],
                    src[off + 1],
                    src[off + 2],
                    src[off + 3],
                ]),
                AsioSampleFormat::Int32Lsb16 => {
                    let v = i32::from_le_bytes([
                        src[off],
                        src[off + 1],
                        src[off + 2],
                        src[off + 3],
                    ]);
                    (v as f32) * G16
                }
                AsioSampleFormat::Int32Lsb24 => {
                    let v = i32::from_le_bytes([
                        src[off],
                        src[off + 1],
                        src[off + 2],
                        src[off + 3],
                    ]);
                    (v as f32) * G24
                }
            };
            plane[frame] = sample;
        }
    }
}

/// Fused planar-to-interleaved conversion for multi-channel hardware buffers
/// with NaN-to-zero saturation clamping.
pub fn interleave_from_planar_f32(
    format: AsioSampleFormat,
    src_planes: &[&[f32]],
    dst: &mut [u8],
) {
    let channels = src_planes.len();
    if channels == 0 {
        return;
    }
    let stride = format.byte_stride();
    let frame_bytes = channels.saturating_mul(stride);
    if frame_bytes == 0 {
        return;
    }
    let frames = src_planes
        .iter()
        .map(|p| p.len())
        .min()
        .unwrap_or(0)
        .min(dst.len() / frame_bytes);
    if frames == 0 {
        return;
    }

    const MAX16: f32 = 32_767.0;
    const MAX24: f32 = 8_388_607.0;
    const MAX32: f64 = 2_147_483_647.0;

    for frame in 0..frames {
        let frame_base = frame * frame_bytes;
        for (ch, plane) in src_planes.iter().enumerate() {
            let off = frame_base + ch * stride;
            let raw = plane[frame];
            let s = if raw.is_nan() {
                0.0
            } else {
                raw.clamp(-1.0, 1.0)
            };
            match format {
                AsioSampleFormat::Int16Lsb => {
                    let b = ((s * MAX16) as i16).to_le_bytes();
                    dst[off..off + 2].copy_from_slice(&b);
                }
                AsioSampleFormat::Int24Lsb => {
                    let b = ((s * MAX24) as i32).to_le_bytes();
                    dst[off..off + 3].copy_from_slice(&b[..3]);
                }
                AsioSampleFormat::Int32Lsb => {
                    let b = ((f64::from(s) * MAX32) as i32).to_le_bytes();
                    dst[off..off + 4].copy_from_slice(&b);
                }
                AsioSampleFormat::Float32Lsb => {
                    let b = raw.to_le_bytes();
                    dst[off..off + 4].copy_from_slice(&b);
                }
                AsioSampleFormat::Int32Lsb16 => {
                    let b = ((s * MAX16) as i32).to_le_bytes();
                    dst[off..off + 4].copy_from_slice(&b);
                }
                AsioSampleFormat::Int32Lsb24 => {
                    let b = ((s * MAX24) as i32).to_le_bytes();
                    dst[off..off + 4].copy_from_slice(&b);
                }
            }
        }
    }
}

/// Zero-copy single-pass ring-to-driver conversion out of a [`ContiguousSpscFifo`].
///
/// In `MirroredVm` mode, reads all available frames up to `frames` as ONE single
/// contiguous `&[f32]` slice and invokes the SIMD format converter directly into
/// `dst` with zero stack batching copy and zero wraparound branching.
pub fn read_contiguous_fifo_into_asio_buffer(
    fifo: &ContiguousSpscFifo,
    format: AsioSampleFormat,
    dst: &mut [u8],
    frames: usize,
) -> usize {
    let stride = format.byte_stride();
    let max_frames = frames.min(dst.len() / stride);
    if max_frames == 0 {
        return 0;
    }
    let mut consumed = 0usize;
    while consumed < max_frames {
        let remaining = max_frames - consumed;
        let got = fifo.read_contiguous(remaining, |src| {
            let start = consumed * stride;
            let end = start + src.len() * stride;
            convert_from_float(format, src, &mut dst[start..end]);
        });
        if got == 0 {
            break;
        }
        consumed += got;
    }
    if consumed < max_frames {
        dst[consumed * stride..max_frames * stride].fill(0);
    }
    consumed
}

/// Single-pass ring-to-driver output conversion: reads `frames` directly out of
/// `fifo` in L1-resident 64-sample SIMD batches and converts them straight into
/// `dst` without an intermediate full-block scratch buffer. Zero-fills any
/// trailing underrun frames. Returns the number of real frames consumed.
pub fn read_fifo_into_asio_buffer(
    fifo: &SpscFifo,
    format: AsioSampleFormat,
    dst: &mut [u8],
    frames: usize,
) -> usize {
    let stride = format.byte_stride();
    let max_frames = frames.min(dst.len() / stride);
    if max_frames == 0 {
        return 0;
    }
    let consumed = fifo.read_batched::<64, _>(max_frames, |offset, batch| {
        let start = offset * stride;
        let end = start + batch.len() * stride;
        convert_from_float(format, batch, &mut dst[start..end]);
    });
    if consumed < max_frames {
        dst[consumed * stride..max_frames * stride].fill(0);
    }
    consumed
}

/// Decoded ASIO output channel route (`mix_index` + `channel_index`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OutputRoute {
    pub mix_index: i32,
    pub channel_index: i32,
}

/// Encodes a `(mix_index, channel_index)` pair into the OBS property bitmask format:
/// `channel_index + (1 << (mix_index + 4))`.
#[must_use]
pub const fn encode_output_route(mix_index: usize, channel_index: usize) -> i64 {
    (channel_index as i64) + (1i64 << (mix_index + 4))
}

/// Decodes a property bitmask into an [`OutputRoute`], matching upstream `win-asio.c`.
#[must_use]
pub fn decode_output_route(encoded: i64, channel_count: usize) -> OutputRoute {
    let muted = OutputRoute {
        mix_index: -1,
        channel_index: -1,
    };
    if encoded < 0 {
        return muted;
    }
    let ch_limit = channel_count.min(MAX_OBS_AUDIO_CHANNELS);
    for mix in 0..=MAX_AUDIO_MIXES {
        let base = 1i64 << (mix + 4);
        for ch in 0..ch_limit {
            if encoded == base + (ch as i64) {
                return OutputRoute {
                    mix_index: mix as i32,
                    channel_index: ch as i32,
                };
            }
        }
    }
    muted
}

/// Blacklisted ASIO drivers taken from JUCE + Realtek ASIO (plus Yamaha Steinberg
/// USB ASIO in Debug builds, matching upstream commit `669f675dec`).
const RELEASE_BLACKLIST: [&str; 3] = [
    "ASIO DirectX Full Duplex",
    "ASIO Multimedia Driver",
    "Realtek ASIO",
];

const DEBUG_EXTRA_BLACKLIST: &str = "Yamaha Steinberg USB ASIO";

/// Returns whether an ASIO driver name is blacklisted.
#[must_use]
pub fn is_blacklisted_driver(name: &str, debug_build: bool) -> bool {
    if RELEASE_BLACKLIST.contains(&name) {
        return true;
    }
    debug_build && name == DEBUG_EXTRA_BLACKLIST
}

/// Computes the 64-bit active-input-channel bitmask from active client mappings.
/// Channels `< 0` or `>= 64` are ignored.
#[must_use]
pub fn compute_active_input_mask(client_routes: &[&[i32]]) -> u64 {
    let mut mask = 0u64;
    for routes in client_routes {
        for &ch in *routes {
            if (0..64).contains(&ch) {
                mask |= 1u64 << (ch as u32);
            }
        }
    }
    mask
}

/// Lock-free real-time state bank for one ASIO device.
///
/// Holds per-channel cache-line-padded SPSC FIFOs for output playback, an atomic
/// active-input-channel bitmask, cached OBS speaker/channel configuration, and
/// deferred RT diagnostic flags so `bufferSwitch` never locks, allocates, logs,
/// or queries global OBS state.
pub struct AsioDeviceBank {
    output_fifos: Vec<ContiguousSpscFifo>,
    active_input_mask: AtomicU64,
    cached_speakers: AtomicU32,
    cached_obs_channels: AtomicU32,
    input_latency_samples: AtomicU32,
    output_latency_samples: AtomicU32,
    input_monitor_supported: AtomicBool,
    clear_requested: AtomicBool,
    time_info_compat_warn_pending: AtomicBool,
    time_info_compat_warned: AtomicBool,
}

impl AsioDeviceBank {
    /// Creates a lock-free bank for `output_channels` with `block_frames` per ASIO callback.
    #[must_use]
    pub fn new(output_channels: usize, block_frames: usize) -> Option<Self> {
        let count = output_channels.min(MAX_DEVICE_CHANNELS);
        let min_cap = block_frames.max(1).checked_mul(ASIO_OUTPUT_FIFO_BLOCKS)?;
        let mut output_fifos = Vec::with_capacity(count);
        for _ in 0..count {
            output_fifos.push(ContiguousSpscFifo::new(min_cap)?);
        }
        Some(Self {
            output_fifos,
            active_input_mask: AtomicU64::new(0),
            cached_speakers: AtomicU32::new(0),
            cached_obs_channels: AtomicU32::new(0),
            input_latency_samples: AtomicU32::new(0),
            output_latency_samples: AtomicU32::new(0),
            input_monitor_supported: AtomicBool::new(false),
            clear_requested: AtomicBool::new(false),
            time_info_compat_warn_pending: AtomicBool::new(false),
            time_info_compat_warned: AtomicBool::new(false),
        })
    }

    /// Number of output channels managed by this bank.
    #[must_use]
    pub fn output_channels(&self) -> usize {
        self.output_fifos.len()
    }

    /// Producer-side write of planar `f32` audio into output channel `ch`.
    pub fn write_output(&self, ch: usize, samples: &[f32]) -> usize {
        let Some(fifo) = self.output_fifos.get(ch) else {
            return 0;
        };
        fifo.write(samples)
    }

    /// Consumer-side (RT callback) zero-copy single-pass render from channel
    /// `ch`'s contiguous FIFO directly into the ASIO driver buffer `dst`.
    pub fn render_output_channel(
        &self,
        ch: usize,
        format: AsioSampleFormat,
        dst: &mut [u8],
        frames: usize,
    ) -> usize {
        let Some(fifo) = self.output_fifos.get(ch) else {
            clear_hardware_buffer(format, dst, frames);
            return 0;
        };
        read_contiguous_fifo_into_asio_buffer(fifo, format, dst, frames)
    }

    /// Requests consumer-side clearing of all output FIFOs on the next RT callback.
    pub fn request_clear(&self) {
        self.clear_requested.store(true, Ordering::Release);
    }

    /// Returns true while a clear request has not yet been honored by the RT thread.
    #[must_use]
    pub fn clear_pending(&self) -> bool {
        self.clear_requested.load(Ordering::Acquire)
    }

    /// Called on the RT callback thread to honor a pending clear request.
    pub fn poll_and_clear(&self) {
        if self.clear_requested.swap(false, Ordering::AcqRel) {
            for fifo in &self.output_fifos {
                fifo.clear();
            }
        }
    }

    /// Updates the bitmask of hardware input channels referenced by active sources.
    pub fn set_active_input_mask(&self, mask: u64) {
        self.active_input_mask.store(mask, Ordering::Release);
    }

    /// Reads the active-input-channel bitmask on the RT callback thread.
    #[must_use]
    pub fn active_input_mask(&self) -> u64 {
        self.active_input_mask.load(Ordering::Acquire)
    }

    /// Updates the cached OBS speaker layout and channel count (called off-RT).
    pub fn set_cached_audio_info(&self, speakers: u32, obs_channels: u32) {
        self.cached_speakers.store(speakers, Ordering::Release);
        self.cached_obs_channels
            .store(obs_channels, Ordering::Release);
    }

    /// Reads `(speakers, obs_channels)` on the RT callback thread without touching OBS globals.
    #[must_use]
    pub fn cached_audio_info(&self) -> (u32, u32) {
        (
            self.cached_speakers.load(Ordering::Acquire),
            self.cached_obs_channels.load(Ordering::Acquire),
        )
    }

    /// Records from the RT thread that a driver unexpectedly invoked `bufferSwitchTimeInfo`
    /// without logging on the RT thread.
    pub fn note_time_info_compat(&self) {
        if !self.time_info_compat_warned.swap(true, Ordering::AcqRel) {
            self.time_info_compat_warn_pending
                .store(true, Ordering::Release);
        }
    }

    /// Polls (off the RT thread) whether the compatibility warning should be logged.
    pub fn take_time_info_compat_warning(&self) -> bool {
        self.time_info_compat_warn_pending
            .swap(false, Ordering::AcqRel)
    }

    /// Updates hardware input/output latencies (in samples) reported by `kAsioLatenciesChanged`.
    pub fn set_latencies(&self, input_samples: u32, output_samples: u32) {
        self.input_latency_samples
            .store(input_samples, Ordering::Release);
        self.output_latency_samples
            .store(output_samples, Ordering::Release);
    }

    /// Reads the last reported `(input_samples, output_samples)` hardware latencies.
    #[must_use]
    pub fn latencies(&self) -> (u32, u32) {
        (
            self.input_latency_samples.load(Ordering::Acquire),
            self.output_latency_samples.load(Ordering::Acquire),
        )
    }

    /// Records whether the driver supports hardware direct input monitoring (`kAsioSupportsInputMonitor`).
    pub fn set_input_monitor_supported(&self, supported: bool) {
        self.input_monitor_supported
            .store(supported, Ordering::Release);
    }

    /// Returns whether the driver reported `kAsioSupportsInputMonitor`.
    #[must_use]
    pub fn input_monitor_supported(&self) -> bool {
        self.input_monitor_supported.load(Ordering::Acquire)
    }

    /// Returns true if the output ring bank is backed by a mirrored VM ring buffer.
    #[must_use]
    pub fn ring_backing_is_mirrored(&self) -> bool {
        self.output_fifos
            .first()
            .is_some_and(|f| f.backing() == RingBacking::MirroredVm)
    }
}
