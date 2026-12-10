//! macOS CoreAudio HAL low-latency buffer negotiation, Aggregate Device multi-channel
//! routing, and lock-free HAL monitoring ring buffer (#6353).

use core::sync::atomic::{AtomicU64, Ordering};

use crate::contiguous_ring::ContiguousSpscFifo;

/// User-selectable CoreAudio HAL buffer frame sizes.
pub const VALID_COREAUDIO_BUFFER_FRAMES: &[u32] = &[32, 64, 128, 256];

/// Negotiate `kAudioDevicePropertyBufferFrameSize` clamped to the device's supported range.
/// Returns `None` when `requested == 0` (keep device default) or when the range is invalid.
pub fn negotiate_hal_buffer_frames(
    requested: u32,
    min_frames: u32,
    max_frames: u32,
) -> Option<u32> {
    if requested == 0 || min_frames == 0 || min_frames > max_frames {
        return None;
    }
    Some(requested.clamp(min_frames, max_frames))
}

/// Build an Aggregate Device channel map for `obs_channels` starting at `channel_offset`
/// within a device exposing `device_channels` total inputs. Out-of-range slots map to `-1`.
pub fn build_aggregate_channel_map(
    obs_channels: usize,
    device_channels: usize,
    channel_offset: usize,
) -> Vec<i32> {
    (0..obs_channels)
        .map(|ch| {
            let mapped = channel_offset.saturating_add(ch);
            if mapped < device_channels {
                i32::try_from(mapped).unwrap_or(-1)
            } else {
                -1
            }
        })
        .collect()
}

/// Lock-free multi-channel ring buffer feeding a CoreAudio HAL `AudioDeviceIOProc`
/// without locks, allocations, or `deque` copies on the RT thread.
pub struct CoreAudioHalRing {
    rings: Vec<ContiguousSpscFifo>,
    underrun_frames: AtomicU64,
    overrun_frames: AtomicU64,
}

impl CoreAudioHalRing {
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
            underrun_frames: AtomicU64::new(0),
            overrun_frames: AtomicU64::new(0),
        })
    }

    pub fn channels(&self) -> usize {
        self.rings.len()
    }

    /// Push planar `f32` audio frames from OBS into the HAL ring without blocking.
    pub fn push_planar(&self, planes: &[&[f32]]) -> usize {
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
            self.overrun_frames
                .fetch_add((requested - to_write) as u64, Ordering::Relaxed);
        }
        if to_write == 0 {
            return 0;
        }

        for (ring, plane) in self.rings.iter().zip(planes.iter()) {
            let written = ring.write(&plane[..to_write]);
            debug_assert_eq!(written, to_write);
        }
        to_write
    }

    /// Pull interleaved `f32` frames on the CoreAudio HAL RT thread; zero-fills any underrun.
    pub fn pull_interleaved(&self, out_interleaved: &mut [f32]) -> usize {
        let channels = self.rings.len();
        if channels == 0 || out_interleaved.len() < channels {
            return 0;
        }
        let requested = out_interleaved.len() / channels;
        let readable = self
            .rings
            .iter()
            .map(ContiguousSpscFifo::readable_frames)
            .min()
            .unwrap_or(0);
        let to_read = requested.min(readable);

        const CHUNK: usize = 256;
        let mut scratch = [0.0f32; CHUNK];
        let mut frame_off = 0;
        while frame_off < to_read {
            let step = (to_read - frame_off).min(CHUNK);
            for (ch, ring) in self.rings.iter().enumerate() {
                let read = ring.read(&mut scratch[..step]);
                debug_assert_eq!(read, step);
                for (i, &sample) in scratch[..step].iter().enumerate() {
                    out_interleaved[(frame_off + i) * channels + ch] = sample;
                }
            }
            frame_off += step;
        }

        if to_read < requested {
            out_interleaved[to_read * channels..requested * channels].fill(0.0);
            self.underrun_frames
                .fetch_add((requested - to_read) as u64, Ordering::Relaxed);
        }
        to_read
    }

    /// Pull planar `f32` frames on the CoreAudio HAL RT thread; zero-fills any underrun.
    pub fn pull_planar(&self, out_planes: &mut [&mut [f32]]) -> usize {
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

    pub fn underrun_frames(&self) -> u64 {
        self.underrun_frames.load(Ordering::Relaxed)
    }

    pub fn overrun_frames(&self) -> u64 {
        self.overrun_frames.load(Ordering::Relaxed)
    }
}
