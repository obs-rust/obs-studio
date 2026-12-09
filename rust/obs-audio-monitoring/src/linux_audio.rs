//! Linux low-latency audio helpers: ALSA `mmap` access selection and fused `S24_3LE`
//! widening, PipeWire `SPA_DATA_MemFd` / `PW_KEY_NODE_LATENCY` quantum negotiation,
//! and JACK2 RT-safe SPSC ring handoff (#6353).

use core::sync::atomic::{AtomicU64, Ordering};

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
    supports_mmap_interleaved: bool,
    supports_mmap_noninterleaved: bool,
    supports_rw_interleaved: bool,
) -> Option<AlsaAccessMode> {
    if supports_mmap_interleaved {
        Some(AlsaAccessMode::MmapInterleaved)
    } else if supports_mmap_noninterleaved {
        Some(AlsaAccessMode::MmapNonInterleaved)
    } else if supports_rw_interleaved {
        Some(AlsaAccessMode::RwInterleaved)
    } else {
        None
    }
}

/// Widen packed 24-bit little-endian signed samples (`S24_3LE`) directly into `i32`
/// (left-justified in the upper 24 bits, matching OBS's `AUDIO_FORMAT_32BIT`).
/// Returns the number of widened samples written to `dst`.
pub fn widen_s24_3le_to_s32(src: &[u8], dst: &mut [i32]) -> usize {
    let (chunks, _) = src.as_chunks::<3>();
    let count = chunks.len().min(dst.len());
    for (out, chunk) in dst[..count].iter_mut().zip(chunks) {
        let bits = (u32::from(chunk[0]) << 8)
            | (u32::from(chunk[1]) << 16)
            | (u32::from(chunk[2]) << 24);
        *out = bits as i32;
    }
    count
}

/// Format `PW_KEY_NODE_LATENCY` (`"<quantum>/<sample_rate>"`) for a PipeWire stream.
pub fn format_node_latency(quantum_frames: u32, sample_rate: u32) -> Option<String> {
    if sample_rate == 0 || !VALID_PIPEWIRE_QUANTA.contains(&quantum_frames) {
        return None;
    }
    Some(format!("{quantum_frames}/{sample_rate}"))
}

/// Check whether a PipeWire audio buffer qualifies for zero-copy planar `f32` pass-through.
pub fn is_zero_copy_planar_f32(
    spa_format_f32p: bool,
    data_is_memfd: bool,
    planes: usize,
    channels: usize,
) -> bool {
    spa_format_f32p && data_is_memfd && channels > 0 && planes >= channels
}

/// Lock-free planar SPSC ring bridge decoupling a real-time JACK process callback
/// from non-RT OBS audio delivery or output consumption.
pub struct JackRtBridge {
    rings: Vec<ContiguousSpscFifo>,
    last_timestamp_ns: AtomicU64,
    dropped_frames: AtomicU64,
    underrun_frames: AtomicU64,
}

impl JackRtBridge {
    pub fn new(channels: usize, capacity_frames: usize) -> Option<Self> {
        if channels == 0 || capacity_frames < 2 {
            return None;
        }
        let mut rings = Vec::with_capacity(channels);
        for _ in 0..channels {
            rings.push(ContiguousSpscFifo::new(capacity_frames)?);
        }
        Some(Self {
            rings,
            last_timestamp_ns: AtomicU64::new(0),
            dropped_frames: AtomicU64::new(0),
            underrun_frames: AtomicU64::new(0),
        })
    }

    pub fn channels(&self) -> usize {
        self.rings.len()
    }

    /// Push planar `f32` frames from the RT thread without locking or allocating.
    /// Drops excess frames if any channel ring is full and records them atomically.
    pub fn push_planar(&self, planes: &[&[f32]], timestamp_ns: u64) -> usize {
        if planes.len() < self.rings.len() || self.rings.is_empty() {
            return 0;
        }
        let requested = planes[..self.rings.len()]
            .iter()
            .map(|p| p.len())
            .min()
            .unwrap_or(0);
        if requested == 0 {
            return 0;
        }

        let writable = self
            .rings
            .iter()
            .map(ContiguousSpscFifo::writable_frames)
            .min()
            .unwrap_or(0);
        let to_write = requested.min(writable);
        if to_write < requested {
            self.dropped_frames
                .fetch_add((requested - to_write) as u64, Ordering::Relaxed);
        }
        if to_write == 0 {
            return 0;
        }

        for (ring, plane) in self.rings.iter().zip(planes.iter()) {
            let written = ring.write(&plane[..to_write]);
            debug_assert_eq!(written, to_write);
        }
        self.last_timestamp_ns
            .store(timestamp_ns, Ordering::Release);
        to_write
    }

    /// Drain available planar `f32` frames on the non-RT consumer thread.
    pub fn pop_planar(&self, out_planes: &mut [&mut [f32]]) -> (usize, u64) {
        if out_planes.len() < self.rings.len() || self.rings.is_empty() {
            return (0, 0);
        }
        let max_out = out_planes[..self.rings.len()]
            .iter()
            .map(|p| p.len())
            .min()
            .unwrap_or(0);
        let readable = self
            .rings
            .iter()
            .map(ContiguousSpscFifo::readable_frames)
            .min()
            .unwrap_or(0);
        let to_read = max_out.min(readable);
        if to_read == 0 {
            return (0, self.last_timestamp_ns.load(Ordering::Acquire));
        }
        let ts = self.last_timestamp_ns.load(Ordering::Acquire);
        for (ring, plane) in self.rings.iter().zip(out_planes.iter_mut()) {
            let read = ring.read(&mut plane[..to_read]);
            debug_assert_eq!(read, to_read);
        }
        (to_read, ts)
    }

    /// Pull planar `f32` frames on the RT JACK output callback; zero-fills any underrun.
    pub fn pull_output_planar(&self, out_planes: &mut [&mut [f32]]) -> usize {
        if out_planes.len() < self.rings.len() || self.rings.is_empty() {
            return 0;
        }
        let requested = out_planes[..self.rings.len()]
            .iter()
            .map(|p| p.len())
            .min()
            .unwrap_or(0);
        let readable = self
            .rings
            .iter()
            .map(ContiguousSpscFifo::readable_frames)
            .min()
            .unwrap_or(0);
        let to_read = requested.min(readable);
        for (ring, plane) in self.rings.iter().zip(out_planes.iter_mut()) {
            if to_read > 0 {
                let read = ring.read(&mut plane[..to_read]);
                debug_assert_eq!(read, to_read);
            }
            if to_read < requested {
                plane[to_read..requested].fill(0.0);
            }
        }
        if to_read < requested {
            self.underrun_frames
                .fetch_add((requested - to_read) as u64, Ordering::Relaxed);
        }
        to_read
    }

    pub fn dropped_frames(&self) -> u64 {
        self.dropped_frames.load(Ordering::Relaxed)
    }

    pub fn underrun_frames(&self) -> u64 {
        self.underrun_frames.load(Ordering::Relaxed)
    }
}
